# TUI Hardening Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use parallel-subagent-delivery (recommended, for multi-task dispatch) or executing-plans (inline) to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fix the TUI correctness, layout, modal, capability, execution, editing, security, and evidence defects from D93 and both user-adjudicated walkthrough rounds, with complete automated tests and acceptance evidence.

**Architecture:** Extract one action/verb registry module and one guarded dispatch path for keys, palette, footer, action bars, and tree rows; replace per-target capability probing with a single App map filled by one-config batch hydration; repair layout/modal/stream/edit/files contracts and durability outcomes; extract the terminal module and move tests without behavior change.

**Tech Stack:** Rust 2021/MSRV 1.85, existing `ratatui 0.29`/`crossterm 0.28.1`, existing `polyorch-core::fs::FsRoot`, `unicode-width 0.2`; no new crate; no config/lock or query-schema shape change.

**Spec:** [`./DESIGN.md`](./DESIGN.md) (D93 R1-R12 plus both user-adjudicated walkthrough rounds, exact contracts and messages).

> **Status: implemented locally 2026-12-24; final gates and negative proofs passed.**
> Adjudicated D93 + two user-adjudicated walkthrough rounds (2026-12-24); all 16
> walkthrough adjudications and prior plan-review findings are folded into the task
> bodies, interfaces, test names, migration matrix, acceptance matrix, and
> negative-proof matrix below. Evidence:
> [`../governance/tui-hardening-evidence.md`](../../governance/tui-hardening-evidence.md).
> No push, public release, or remote CI claim; real Orca GUI acceptance remains open.

## Global Constraints

- Branch `next`; no push, public tag/release, or remote CI claim; commits use `git commit -s` and C9 shape (`type(scope): lowercase imperative`, subject <=72 chars, bullets <=72 chars); all artifacts English (C4).
- TUI stays a thin frontend over `query_data` and the existing CLI execution engine; launches only the current `polyorch`; no arbitrary shell or external `$EDITOR`; no duplicate scheduler/credentials/redaction.
- All workspace reads/writes go through strict `FsRoot` primitives; no `std::fs` writes in TUI production code; default read-only (`edit_enabled=false`, `show_all=false`); `--plain`/non-TTY/disabled/`--no-mouse`/`--no-color` parity preserved; no new `#[ignore]`.
- No new dependency; no config/lock/schema shape change; query schema keeps the additive optional `verbs` field.
- Layout: Ide iff `w>=100 && body_h>=18`; existing Ide ratios; fallback Stacked iff `w<64 && body_h>=12`, Compact (`w>=64`), Single otherwise; fallback adds Files as fourth full-body focus view; fallback hides/ignores collapse/zoom controls and preserves retained state for return to Ide.
- Test commands (bin-only crate): unit `cargo test --locked -p polyorch-cli --bin polyorch <filter> -- --test-threads=1`; integration `cargo test --locked -p polyorch-cli --test tui_exec <filter> -- --test-threads=1`; core `cargo test --locked -p polyorch-core --lib <filter> -- --test-threads=1`. Never pass two positional test filters; never use `--lib` for `polyorch-cli`.
- Verification after every task: the task's narrow commands below; final gate chain in Task 10 (fmt, clippy, workspace tests, `check.sh --strict`, six lanes, debug rebuild).
- Modified generated-layer rule: edit `.agents/` only; run `decisions_archive.py --write-index`, `context-budget-check.py --write`, and `agents-cli.py sync` when `.agents` changes. Never hand-edit generated files.
- Test-strength rule: never delete or weaken an existing test to make a task pass; migrate its fixture/assertion as listed in the Migration Matrix below or explicitly add an equivalent stronger test. Negative proofs must be planted, observed red, restored, and observed green.

## Review Focus

1. **Modifier-held keys/modal variants:** a user holding Ctrl/Alt while pressing a bare command must never build, clear logs, fold, quit, save, or discard; Confirm/Prompt keys must not accept undocumented modifier variants.
2. **Unknown capability and refresh:** a target whose `describe` failed, was omitted, or was cleared by refresh must never show/execute verbs as supported; every surface must show `action disabled: target capability unknown (describe unavailable)`.
3. **Narrow/tiny geometry and retained state:** 80x24/60x14/tiny terminals must keep Files reachable, avoid overlapping pane hit rects, show prompt errors, return via footer `Files`/`Back`, and let Enter/Space activate rows when Ide collapse/zoom was retained.
4. **Stream/cancel edge cases:** a final unterminated child line appears once on EOF and read error; closed child pipes do not spin; saturated UI channels do not deadlock force-cancel in `abort -> drop receiver -> join` order; draw/poll errors sweep the child group.
5. **Edit/file/durability boundary:** oversize edits cannot self-conflict, read-only/symlink/other/protected rows are refused identically, CRLF preview is clean, exact-width cursor is visible, undo/Tab grouping is predictable, and committed writes never turn into deleted files on unconfirmed durability.

## Acceptance and Test Coverage Matrix

| Requirement / ruling | Owning task(s) | Exact automated tests | Negative proof / gate |
|---|---|---|---|
| R1 scope, no new dependency/no new ignore, full gates | 1a, 12/Task 10 | `cargo test --workspace --locked`; `bash scripts/check.sh --strict`; `bash scripts/ci/run-lane.sh <fast|msrv|integration|security|system|perf>`; exact `git diff --quiet 59b446c..HEAD -- Cargo.toml Cargo.lock`; exact ignore-count check | `check.sh --strict` (`fail=0`), six lanes rc=0, both exact diff checks in Task 10 |
| R2 action/verb engine, 36 actions, `view.focus_files`, unified prefix, palette close, tree selection | 1a, 1b, 3 | `action_registry_covers_36_actions_and_derives_target_verbs`, `ide_dispatch_disabled_errors_use_action_disabled_prefix`, `ide_tree_action_row_selection_precedes_dispatch`, `ide_palette_clean_confirmation_closes_palette`, `ide_view_focus_files_ide_expands_collapsed_files`, `ide_direct_key_action_map_context_matrix` | Task 10 proofs remove `bare_key_allowed`, direct-c bypass, and dispatch prefix |
| R3 Clean confirmation all surfaces | 1a, 1b | `ide_clean_confirmation_covers_shared_surfaces_and_executes_after_confirm`, `ide_direct_c_clean_requires_confirmation_and_cancel_invalidates` | Task 10 direct-c Clean proof |
| R4 modifier/modal discipline; Task 1b vs Task 4 split | 1b, 4 | `ide_normal_ctrl_and_alt_bare_keys_do_not_dispatch`, `ide_normal_quit_guard_and_explicit_ctrl_keys_preserved`, `ide_modal_modifier_discipline_and_clean_delete_prompt_wording`, `ide_unsaved_modal_keys_visible_error_and_footer_hints` | Task 10 modifier/Confirm/Prompt proofs |
| R5 capability single map/batch/one-config/retry | 2 | `target_capabilities_batch_maps_mixed_targets_and_reads_config_once`, `ide_capability_batch_error_clears_stale_known_entries`, `ide_capability_unknown_fails_closed_on_all_surfaces`, `ide_capability_retries_once_on_explicit_selection_and_refresh_not_draw`, `ide_refresh_hydrates_expanded_targets_from_batch_map`, `ide_expand_all_uses_batch_capabilities`, `ide_direct_shortcut_disabled_error_uses_action_disabled_prefix` | Task 10 Unknown fail-open, batch-error clear, cached-Err retry proofs |
| R6 layout/overlap/fallback Files/Stacked/title index/footer toggle/tiny fallback | 3 | `ide_both_sidebar_collapsed_logs_and_main_zoom_rects_disjoint`, `ide_fallback_files_focus_full_body_and_tab_cycle`, `ide_fallback_focus_files_footer_toggle_and_previous_pane`, `ide_stacked_requires_body_height_twelve`, `ide_fallback_ignores_retained_collapse_stub_buttons_and_preserves_zoom`, `ide_tiny_help_palette_footer_fallback`, `tty_fullscreen_narrow_files_focus_footer_toggle_and_edit_entry` | Task 10 overlap, footer toggle, tiny fallback, retained-state proofs |
| R7 prompt errors/NewFile existence/Unsaved widths/confirm & prompt keys | 4 | `path_exists_strict_distinguishes_missing_exists_and_other_errors`, `ide_new_file_prompt_duplicate_and_check_errors_stay_open_and_clear`, `ide_unsaved_modal_adaptive_widths_buttons_and_hit_reset`, `ide_modal_error_rows_priority_and_clear_lifecycle`, `ide_unsaved_modal_keys_visible_error_and_footer_hints`, `ide_modal_modifier_discipline_and_clean_delete_prompt_wording`, `ide_new_file_draft_exclusive_save_race_remains_guard` | Task 10 prompt-error, duplicate check, modal-width, modal-error lifecycle, Unsaved-save-error proofs |
| R8 StreamSource/EOF/read-error/early-close/force order/draw+poll cleanup/disabled gate | 5 | `read_bounded_lines_emits_unterminated_final_line_once_eof_and_error`, `poll_stream_rx_idle_on_closed_receiver_and_increments_wait_counter`, `stream_idle_wait_step_uses_backoff_and_thread_local_count`, `debug_env_hook_gate_is_disabled_when_not_debug`, `force_cancel_drops_receiver_before_join_without_deadlock`, `ide_execution_disabled_gate_blocks_all_start_paths_and_cancel_rules`, `tty_fullscreen_draw_error_after_start_aborts_child_group`, `tty_fullscreen_poll_error_after_start_aborts_child_group` | Task 10 duplicate-send, idle-wait/backoff, hook-gate, force-order, cleanup, disabled-gate proofs |
| R9 edit limits/read-only/undo/Tab/clean-save/CRLF/cursor/scrollbar | 6 | `edit_open_rejects_read_only_0444_and_preserves_writable_modes`, `edit_save_refuses_external_read_only_mode_after_open`, `edit_insert_limit_counts_disk_eol_bytes_and_preserves_state`, `edit_tab_insert_at_limit_is_atomic_single_undo_step`, `edit_undo_groups_insertions_restores_cursor_and_redo`, `edit_undo_limits_enforced_with_cursor_moves_and_groups`, `file_preview_strips_crlf_display_suffix`, `ide_clean_save_skips_io_and_reports_no_changes`, `ide_edit_exact_width_cursor_visible_and_scrollbar_reserved_wheel_only` | Task 10 edit-limit, save-side read-only, undo-group/Tab, CRLF, cursor/scrollbar proofs |
| R10 read-only `[ro]`/priority/NewFile helper/protected scan/stat/focus/Esc/sanitizer/WriteOutcome/fsync | 4, 7a, 7b | `file_tree_marks_read_only_and_protected_priority`, `ide_readonly_markers_precedence_and_early_disabled_errors`, `file_tree_protected_scan_fails_closed_on_non_utf8_and_truncated_listing`, `file_tree_protected_scan_enforces_entry_budget_depth_and_constants`, `file_tree_rename_delete_use_stat_strict_and_reject_symlink_other`, `ide_f2_delete_match_palette_gates_for_protected_and_readonly`, `ide_outline_click_uses_focus_pane_bookkeeping`, `ide_esc_clears_focused_filter_first_all_panes`, `sanitize_escapes_extended_invisible_format_chars`, `write_file_exact_mode_fchmod_before_sync_and_returns_synced`, `write_file_exact_mode_maps_parent_sync_outcomes_and_records_calls`, `create_file_exclusive_maps_outcomes_keeps_unconfirmed_file_and_unlinks_precommit_partial`, `edit_apply_save_result_reconciles_all_write_outcomes`, `save_status_text_maps_three_outcomes` | Task 10 non-UTF-8/truncation/budget, read-only precedence, sanitizer, WriteOutcome/fsync failpoint/no-unlink proofs |
| R11 docs/wrapper/Orca/selector/D92/evidence | 8, 10 | `tui_wrapper_help_contains_required_hardening_markers`, updated `tui_contract_docs_match_implemented_markers`, `tui_docs_forbid_stale_fallback_hidden_and_zero_width_claims`, `ide_orca_guard_detection_uses_injected_six_markers`, `ide_orca_guard_renders_preview_and_edit_titles_with_compensated_width`, `scripts/check-entry.sh` | Task 10 wrapper/docs/stale-claim/Orca proofs; exact no-ignore/no-dependency checks |
| R12 Task 1a/1b + terminal/tests split | 1a, 1b, 9 | All tests above; Task 9 exact command `test "$(cat /tmp/opencode/tui-before.count)" = "$(cat /tmp/opencode/tui-after.count)"` | Task 10 full gate chain + exact count check |
| Scale/regression modes (`--plain`/non-TTY/disabled, `--no-mouse`, `--no-color`, large logs/targets, perf lane) | 2, 3, 5, 6, 10 | Existing `large_log_5000_lines_responsive_below_budget`, `many_targets_app` coverage via `tui_fullscreen`; `target_capabilities_batch_maps_mixed_targets_and_reads_config_once`; `file_tree_protected_scan_enforces_entry_budget_depth_and_constants`; `ide_edit_exact_width_cursor_visible_and_scrollbar_reserved_wheel_only`; existing mode tests `ide_edit_gate_default_off_*`, `help_content_and_no_mouse_parity`, `draw_color_and_no_color_cells_and_tokens`, `tty_fullscreen_frozen_edit_lock_and_no_mouse_tiny_modal_fallback`, `tui_view` line-mode tests; perf lane | Task 10 runs full workspace `cargo test --workspace --locked` (including all named tests) + six lanes; targeted mode tests recorded by command in evidence; no weakened parity expectations |

## Pre-Flight Test Migration Matrix

| Existing test/helper | Migration action |
|---|---|
| `action_registry_covers_initial_actions_and_disabled_reasons` and palette tests asserting `35` / `35/35` | Update to 36 actions with `view.focus_files` appended; assert target metadata equals `TARGET_VERBS`; update counts/labels. |
| `sample_app`, `app_for`, `config_app`, `ide_flags_app`, `sample_app()` fixtures | Add helper to seed `capabilities` Known for test targets and set `disabled: None` for positive unit tests; add explicit disabled/Unknown variants in new tests. |
| `lazy_describe_cache_and_error_event`; Task 1b test `ide_direct_shortcut_disabled_error_uses_action_disabled_prefix` | Rewrite expect for explicit selection/refresh retry-once policy (draw no-retry); Task 2 migrates Task 1b test seed from legacy `details` to `App.capabilities: Known`. |
| `ide_show_all_*`, `ide_details_action_bar_*`, `task_execution_request_and_disabled_target_verbs`, `execution_context_focus_and_selection_verb_reasons_shared_by_keys_palette_footer`, `ide_edit_gate_default_off_*`, protected-path tests | Replace raw direct status assertions with unified `action disabled: <reason>` where the path is dispatched; preserve protected/read-only precedence expectations. |
| `RunningJob { ... rx, ... }` production constructor at `tui_fullscreen.rs:4213` and test constructors at `9588,9643,10616,11452,12000,12818,12845,15600` | Change all to `rx: Some(rx)`; test constructors wrap receiver; adapt `service_running` tests. |
| Task 1a PTY action counts (`tests/tui_exec.rs:2781-2956` `Actions (35/35)` etc); Task 1b raw status tests (`tui_fullscreen.rs:13469,13476,14601`); Task 4 Clean/prompt & conflict wording (`tests/tui_exec.rs:2837,3271`, `tui_fullscreen.rs:12169`, `ide_guard_save_conflict_retains_buffer_and_modal`); direct `App::from_queries` test constructions (`tui_fullscreen.rs:13456,13482,13492,15641`) | Task 1a updates PTY counts to 36 and PTY/fullscreen asserts; Task 1b updates raw direct-key status expectations (`x`/Ctrl-E etc); Task 4 updates Clean/Delete prompt/conflict wording including PTY and modal_error assertions; Task 5 sets `disabled: None` in positive direct-construction test fixtures (explicit `Some` in disabled tests). |
| `edit_save_captures_and_preserves_0444_0600_0755_plain_mode_bits` | Replace 0444-open portion with `edit_open_rejects_read_only_0444_and_preserves_writable_modes`; add `[ro]`/enablement tests. |
| Old undo step/byte-cap test using one-char inserts | Rewrite `edit_undo_limits_enforced_with_cursor_moves_and_groups`: insert groups separated by cursor moves/newlines; assert 64-step/1 MiB caps and cursor restore. |
| `type_text` helpers in `tui_edit.rs` and `tui_fullscreen.rs` | Handle new `Result<(), &'static str>` calls (`.expect(...)`/propagate) so clippy `-D warnings` passes. |
| `ide_new_file_draft_discard...`, `edit_new_draft_first_save_exclusive_then_second_save_replaces` | Update to prompt-level existence rejection; add missing-name draft, exclusive race/duplicate-save, and replacement-after-first-save coverage. |
| `tui_layout` old Tab cycle/fallback tests (`ide_single_compact_stacked_tab_cycle_does_not_trap`, `tui_layout.rs:421-442`; `ide_fallback_retains_state_and_focus_normalizes_on_return`, `tui_layout.rs:547`); `Single` `[n/3]` assertions in `tui_fullscreen` | Update to four focusable fallback views, `[n/4]` mapping (Workspace 1/Files 2/Main 3/Logs 4), Stacked `body_h>=12`, retained collapse/zoom semantics. |
| Existing mode/scale tests: `ide_edit_gate_default_off_*`, `help_content_and_no_mouse_parity`, `draw_color_and_no_color_cells_and_tokens`, `tty_fullscreen_frozen_edit_lock_and_no_mouse_tiny_modal_fallback`, `tui_view` line-mode tests, `large_log_5000_lines_responsive_below_budget`, `many_targets_app` | Keep behavior/parity expectations; update action counts/fallback/modal wording; record commands in Task 10/evidence; never delete. |
| PTY `tests/tui_exec.rs` `ide_rect` helper + `[1/3]`/Tab-cycle expectations (`tty_fullscreen_resize_ide_compact_back_focus_and_single_tab_cycle`, lines 1669/2497/3521-3553) | Update helper/expectations in Task 3; add narrow footer-toggle test; keep parser safe for wide glyphs. |
| Orca tests reading ambient env (`tui_fullscreen.rs:13358,15442,15999-16050`) | Set `app.orca_file_link_guard` explicitly; replace detection test with injected lookup; add Edit-title guard assertion. |
| `tests/tui_view.rs` doc markers; footer golden tests `footer_status_tokens_100x30_60x18_40x10_compact_and_palette_order_disabled_reasons`, PTY expected footer tokens; Orca/App fixtures | Update markers/footer tokens for fallback Files/Back, modal keys, capability wording; add direct `polyorch.sh` read/marker and stale-claim negative assertions; all test App fixtures set `orca_file_link_guard=false`, Orca tests set guard explicitly; update `tui_edit` save tests to `WriteOutcome` and mode/undo migrations. |

## File Structure

- Create `crates/polyorch-cli/src/tui_action.rs`: action/verb registry and target capability type/reasons.
- Create `crates/polyorch-cli/src/tui_terminal.rs`: terminal ops/session, panic hook, signals, suspend/reporting.
- Create `crates/polyorch-cli/src/tui_fullscreen/tests.rs`: moved inline fullscreen tests.
- Modify `crates/polyorch-cli/src/tui_fullscreen.rs`, `tui_layout.rs`, `tui_files.rs`, `tui_edit.rs`, `tui_exec.rs`, `tui.rs`, `main.rs`.
- Modify `crates/polyorch-cli/tests/tui_exec.rs`, `tests/tui_view.rs`, `crates/polyorch-core/src/fs.rs`.
- Modify `polyorch.sh`, `scripts/check-entry.sh`, `docs/derived/cli.md`, `docs/tutorials.md`, `docs/plans/tui-ide-layout/DESIGN.md`, `docs/plans/tui-ide-layout/PLAN.md`, `docs/governance/tui-ide-layout-evidence.md`, `docs/plans/README.md`, `.agents/memorys/decisions.md` (D92 clarification under D93), create `docs/governance/tui-hardening-evidence.md`.
- No adapter/provider/config/lock/query-schema shape change; line-mode contract unchanged.

---

### Task 1a: Action/verb registry, shared dispatch, and Clean confirmation

**Files:**
- Create: `crates/polyorch-cli/src/tui_action.rs`
- Modify: `crates/polyorch-cli/src/main.rs` (`mod tui_action;`)
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (remove duplicated `ACTIONS`/`TARGET_ACTION_IDS`/verb helpers; add `dispatch_action`/`execute_action`; route palette/footer/Details/Logs action bars/tree action rows; add `view.focus_files` action; update tests)
- Modify: `crates/polyorch-cli/tests/tui_exec.rs` (PTY `Actions` 35 -> 36 counts)
- Test: inline `tui_fullscreen.rs` tests at this stage (moved in Task 9); PTY action-count assertions

**Interfaces:**
- Consumes current `palette_action_enabled`, `request_execution`, `ConfirmKind`, `dispatch_details_action`, `activate_footer_action`, `outline_click`.
- Produces in `tui_action.rs`: `#[derive(Clone,Copy,Debug,PartialEq,Eq)] pub(crate) ActionDef { pub(crate) id, title: &'static str, shortcut: Option<&'static str>, footer_label: &'static str }`; same derives/visibility `TargetVerbDef { verb, action_id, title, shortcut, footer_label, unsupported_reason: &'static str }`; `TARGET_VERBS` (build/test/pack/run/clean order), `all_actions() -> Vec<ActionDef>`, `action_def(id)`, `target_action_verb(id)`, `target_unsupported_verb_reason(verb)` from `unsupported_reason`, `target_action_ids() -> &'static [&'static str]`; `all_actions()` yields the 5 target ActionDefs derived from TARGET_VERBS first (existing order), then existing non-target actions in existing order, then `view.focus_files` last (36 total).
- Produces on `App`: `dispatch_action(action_id, flags, now_ms) -> KeyOutcome` and `execute_action(action_id, flags, now_ms)`; `view.focus_files` enablement/execution in Ide (focus Files; expand if collapsed); palette closes before Clean confirm; tree action rows call `set_selection`/`focus_pane(Workspace)` before dispatch; all disabled statuses use `action disabled: <reason>`.

- [x] **Step 1: Write failing tests**

Add/update in `tui_fullscreen.rs`:
- `action_registry_covers_36_actions_and_derives_target_verbs`: `all_actions()` ids equal existing 35 plus `view.focus_files`; target action shortcut/label/reason equals `TARGET_VERBS` fields; all ids unique; no quit/shell entries.
- `ide_dispatch_disabled_errors_use_action_disabled_prefix`: unsupported target verb through palette/footer/bar/tree and non-executable selection report `action disabled: <reason>`.
- `ide_clean_confirmation_covers_shared_surfaces_and_executes_after_confirm`: fresh App per surface: palette Enter/click, Details Clean click/Enter, tree Clean action row Enter/click; each first sets `ConfirmKind::Clean { .. }` and `running.is_none()`; confirming via `handle_confirm_key(Enter)` starts `clean target:alpha`. Footer dispatch is tested through existing footer-hint actions (`ide_dispatch_disabled_errors_use_action_disabled_prefix` includes footer disabled error); no footer Clean hint is assumed.
- `ide_tree_action_row_selection_precedes_dispatch`: select target alpha, click beta action row; assert selection becomes `TargetAction{target:beta,..}`, focus Workspace, and job selector is `target:beta` (not alpha).
- `ide_palette_clean_confirmation_closes_palette`: palette Clean confirmation leaves `palette_open == false`, cancel keeps it closed.
- `ide_view_focus_files_ide_expands_collapsed_files`: collapse Files in Ide, trigger `view.focus_files` via palette and dispatch, assert Files expanded and focused; second dispatch in Ide leaves focus on Files (footer Files/Back is fallback-only, tested in Task 3).
- Migrate raw status assertions from Migration Matrix to the unified prefix where applicable.

Run: `cargo test --locked -p polyorch-cli --bin polyorch action_registry_covers_36_actions -- --test-threads=1`
Expected: FAIL (missing module/action/new behavior).

- [x] **Step 2: Implement registry and shared dispatch**

Create `tui_action.rs` as specified; target metadata lives only in `TARGET_VERBS`; `all_actions()` yields target actions derived from `TARGET_VERBS` first (build/test/pack/run/clean), then existing non-target actions in existing order, then `view.focus_files` last. Remove duplicated definitions from `tui_fullscreen.rs` and import `tui_action`. Implement `dispatch_action`: `palette_action_enabled` Err -> status `action disabled: {reason}`; `target.clean` -> close palette, set `ConfirmKind::Clean` target from `selection_parent_target`, return; otherwise `execute_action`. Implement `execute_action` with existing dispatch body (including `view.focus_files`); route palette key/mouse, footer `FooterAction::Action`, Details/Logs action bars, tree action rows through it; remove unreachable footer Clean special branch; in tree action row set selection and focus before dispatch. `confirm_accept` Clean validates current target/enablement and calls `execute_action("target.clean")`. Update palette ordering for `view.focus_files`.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
Expected: PASS.

- [x] **Step 3: Commit**

```bash
git add crates/polyorch-cli/src/tui_action.rs crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/src/main.rs crates/polyorch-cli/tests/tui_exec.rs
git commit -s -m "feat(tui): add action registry and shared dispatch"
```

---

### Task 1b: Normal key map, modifier discipline, and direct-key routing

**Files:**
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (`handle_key` Normal branch, direct key mapping, modifier gate; no Confirm/Prompt handler changes)
- Test: inline `tui_fullscreen.rs` tests

**Interfaces:**
- Consumes Task 1a `dispatch_action`, `target_action_ids`, `action_def`.
- Produces `fn bare_key_allowed(key: &KeyEvent) -> bool` (no CONTROL/ALT), `fn direct_action_id(app: &App, key: KeyEvent) -> Option<&'static str>`; exact map: `b/t/p/c` target verbs; `r` -> `task.run` when `Selection::Node(Task)` else `target.run`; `x` -> `execution.cancel`; `f/w/l/g/G` -> Logs actions only in Logs focus, `w` -> `main.toggle_wrap` in Main, `/` -> `files.filter` in Files else `view.filter`; `?` -> `help.show`, `z` -> `view.toggle_zoom`, `h` -> `view.toggle_pane_collapse`, `Ctrl-E` -> `view.toggle_edit`, `Ctrl-R`/`F5` -> `view.refresh`; `e` -> `files.edit` in Files / `main.edit` in Main; `n/N/F2/Delete/e/a` in Files; `Ctrl-P`/`:` palette; `q` quit. Navigation/Enter/Space/Tab/Esc/q are not `ActionDef` entries and stay direct but modifier-gated.

- [x] **Step 1: Write failing tests**

- `ide_normal_ctrl_and_alt_bare_keys_do_not_dispatch`: in Workspace with logs populated, send Ctrl-B/T/L/H/Q and Alt-B/T/L/H/Q; assert no build/test, no log clear, no fold change, no quit, `KeyOutcome::Continue` for Ctrl-Q; send Ctrl-P separately and assert palette opens/only palette.
- `ide_direct_key_action_map_context_matrix`: target b/t/p/c map target verbs; task `r` maps `task.run` and starts run; target `r` maps `target.run`; `e` in Files maps `files.edit`, `e` in Main preview maps `main.edit`; `w` Main maps wrap, `w` Logs maps log wrap; `/` Files maps files filter, `/` Workspace maps workspace filter; `x` idle reports `action disabled: no running execution`; `z/h/?` work only unmodified.
- `ide_direct_c_clean_requires_confirmation_and_cancel_invalidates`: press `c` -> `ConfirmKind::Clean`, no running; Esc cancels; selection change invalidates; confirm starts clean.
- `ide_direct_shortcut_disabled_error_uses_action_disabled_prefix`: target with only build supported (seed via current details fixture; Task 2 migrates seed to capabilities); press `t` -> exact prefixed status; update old pinned raw assertion.
- `ide_normal_quit_guard_and_explicit_ctrl_keys_preserved`: q opens unsaved guard when dirty, Ctrl-C cancels/quits via guard, Ctrl-E toggles edit gate, Ctrl-R refreshes, F5 refreshes, Alt-q/Ctrl-q does not quit.

Run: `cargo test --locked -p polyorch-cli --bin polyorch ide_normal_ctrl_and_alt_bare_keys -- --test-threads=1`
Expected: FAIL.

- [x] **Step 2: Implement Normal key routing and modifier gate**

In `handle_key` Normal path: gate all bare shortcuts with `bare_key_allowed`; keep explicit Ctrl-C/Ctrl-Z/Ctrl-E/Ctrl-P/Ctrl-R/Ctrl-U branches; map keys through `direct_action_id` and call `dispatch_action`; keep navigation/Enter/Space/Tab/Esc/q explicit with no Ctrl/Alt acceptance; remove raw `request_execution` calls from Normal keys. Do not modify Confirm/Prompt handlers or modal key precedence (Task 4 owns these). Update existing keymap tests per Migration Matrix.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
Expected: PASS.

- [x] **Step 3: Commit**

```bash
git add crates/polyorch-cli/src/tui_fullscreen.rs
git commit -s -m "fix(tui): enforce normal key map and modifiers"
```

---

### Task 2: Batch target capability map and fail-closed retry policy

**Files:**
- Modify: `crates/polyorch-cli/src/tui_action.rs` (`TargetCapability`)
- Modify: `crates/polyorch-cli/src/main.rs` (`target_capabilities`, pure `build_target_capabilities_from_config`, test load counter)
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (`App.capabilities`, `target_verb_enabled`, hydrate/refresh/expand_all, explain selection retry; `DescribeInfo` display-only)
- Test: inline `tui_fullscreen.rs` tests and `main.rs` unit tests (`--bin polyorch` filter)

**Interfaces:**
- Consumes `load_config`, `target_verb_names`, `Config`, `NodeKey`, `DescribeInfo`.
- Produces `enum TargetCapability { Known(Vec<String>), Unknown }`; `pub(crate) fn target_capabilities(flags: &Flags) -> Result<HashMap<NodeKey, TargetCapability>, String>` (single `load_config` then `build_target_capabilities_from_config(&root, &cfg)`; `NodeKey`/`NodeKind` are `pub(crate)`); `App.capabilities: HashMap<NodeKey, TargetCapability>`; `App::hydrate_capabilities(&mut self, flags: &Flags)`; `App::apply_capability_result(&mut self, result: Result<HashMap<NodeKey, TargetCapability>, String>)` (Err clears/initializes all model targets Unknown and appends sanitized error); `App::retry_selected_capability(&mut self, flags: &Flags)`; `target_verb_enabled` reads only `capabilities` (target missing/Unknown -> Err exact message). `#[cfg(test)]` `load_config` thread-local counter helper in `main.rs` for batch-load test.

- [x] **Step 1: Write failing tests**

- `target_capabilities_batch_maps_mixed_targets_and_reads_config_once` (in `main.rs` test module): temp workspace with process target build-only, process target all verbs, and cargo target; call `target_capabilities(flags)`; assert map entries Known with exact verb lists, unsupported/adapter-failure target Unknown, and load counter delta is exactly 1.
- `ide_capability_batch_error_clears_stale_known_entries`: App seeded Known; `apply_capability_result(Err("config failed"))` clears all target entries to Unknown, appends sanitized error, all surfaces fail closed (no stale Known execution).
- `ide_capability_unknown_fails_closed_on_all_surfaces`: targets with missing map entry, `Unknown`, cached `Err`, and omitted verbs; assert palette Err unknown, tree `(disabled)`, action-bar disabled, footer/click/Enter/shortcut exact `action disabled: target capability unknown (describe unavailable)`, `exec_plan_for_selection` Err.
- `ide_capability_retries_once_on_explicit_selection_and_refresh_not_draw`: seed cached `Err`/Unknown; draw twice -> no retry and remains Unknown; explicit selection and refresh each retry once; success updates same map key to Known; failure stays Unknown.
- `ide_refresh_hydrates_expanded_targets_from_batch_map`: two expanded/Actions-expanded targets; refresh clears details; both remain correctly enabled/disabled from batch map without per-target describe; unselected target marked disabled where unsupported.
- `ide_expand_all_uses_batch_capabilities`: call dispatch `outline.expand_all`; all targets present in capabilities map; unsupported rows disabled; no describe loop per target.
- Update `sample_app`/`app_for`/`config_app` seeds and `lazy_describe_cache_and_error_event` per Migration Matrix.

Run: `cargo test --locked -p polyorch-cli --bin polyorch target_capabilities_batch -- --test-threads=1`
Expected: FAIL.

- [x] **Step 2: Implement batch map and single-source enablement**

Add `target_capabilities` (NodeKey-keyed) and pure helper in `main.rs` with test load-count helper; in `App` store `capabilities`, hydrate at startup/refresh through `apply_capability_result` (Err clears all target entries Unknown + logs sanitized error), make `target_verb_enabled` read only map, selected describe Some(verbs)->Known / None or Err->Unknown, implement explicit selection/refresh retry once (never draw), `expand_all` triggers batch hydration when map empty otherwise uses existing map without per-target retry. `DescribeInfo.verbs` display-only. Migrate Task1b test seed and fixtures per Migration Matrix.

Run: `cargo test --locked -p polyorch-cli --bin polyorch target_capabilities_batch_maps_mixed_targets_and_reads_config_once -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
Expected: PASS.

- [x] **Step 3: Commit**

```bash
git add crates/polyorch-cli/src/tui_action.rs crates/polyorch-cli/src/main.rs crates/polyorch-cli/src/tui_fullscreen.rs
git commit -s -m "feat(tui): batch target capabilities fail closed"
```

---

### Task 3: Layout overlap, fallback Files view, footer toggle, Stacked breakpoint, tiny fallback

**Files:**
- Modify: `crates/polyorch-cli/src/tui_layout.rs`
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (`App.last_non_files_focus`, `focus_pane`, `pane_title`, `frame_pane`, `draw` fallback/stub, `handle_key` collapse intercept, tiny Help/Palette helpers, footer tokens)
- Modify: `crates/polyorch-cli/tests/tui_exec.rs` (PTY geometry/expectations + narrow Files test)
- Test: `tui_layout.rs` unit tests; inline `tui_fullscreen.rs` tests; PTY test

**Interfaces:**
- Consumes `PaneId`, `PanelState`, `LayoutMode`, `LayoutAreas`, `FooterAction`, `view.focus_files`, `footer_token_plan`, `footer_render`, `clamp_help_scroll`, `palette_viewport_rows`, `ensure_palette_selected_visible`, `palette_activate`.
- Produces: `PaneId::is_visible` true for all four in fallback; `cycle_visible` order Workspace/Files/Main/Logs; `layout_areas` non-Ide focus Files -> `LayoutMode::Single` with only Files rect; Compact iff `w>=64 && body_h>=5`, Stacked iff `w<64 && body_h>=12`, Single otherwise; disjoint rects all branches; `pane_title` Single indices Workspace=1/Files=2/Main=3/Logs=4; `App.last_non_files_focus: PaneId`; fallback footer required order `Tab`, `Files`/`Back`, `Acts`, `?`, `q`; tiny Help/Palette fallback line: Help current wrapped row; Palette `Actions: <sanitized query> > <selected title>` truncated to width (or `Actions: > <title>` if query empty), Up/Down changes, Esc closes, Enter activates, no mouse rects.

- [x] **Step 1: Write failing tests**

- `ide_both_sidebar_collapsed_logs_and_main_zoom_rects_disjoint`: both sidebar collapsed + zoom Logs and separately zoom Main; assert pane rects pairwise disjoint or zero; click center of zoomed pane focuses it and retains zoom; rail still clickable.
- `ide_fallback_files_focus_full_body_and_tab_cycle`: 80x24, 60x14, 40x10: Tab order Workspace->Files->Main->Logs; focus Files yields Single mode, only Files rect body, title `Files [2/4]`; other titles `[1/4]`, `[3/4]`, `[4/4]`; Enter on file opens preview and focuses Main; Esc keeps filter/status-clear semantics.
- `ide_fallback_focus_files_footer_toggle_and_previous_pane`: 80x24/60x14: footer shows clickable `Files` when not focused; click focuses full-body Files and footer shows `Back`; click `Back` returns to previous pane (test previous Main and Workspace); palette `Focus Files` works; modal modes block toggle.
- `ide_stacked_requires_body_height_twelve`: `60x14` body 9 Single; `60x16` body 11 Single; `60x17` body 12 Stacked; `60x18` body 13 Stacked; update existing layout boundary assertions.
- `ide_fallback_ignores_retained_collapse_stub_buttons_and_preserves_zoom`: collapse Workspace + zoom Main in Ide, resize to fallback: no title collapse/zoom hit rects, no stub/ExpandStub, Enter/Space activates selected row; retained zoom/collapse not cleared by Tab/focus in fallback; resize back to Ide restores zoom/collapse.
- `ide_tiny_help_palette_footer_fallback`: `20x4`/`10x3` (popup None) render current Help row / `Actions: <query> > <selected title>` line in footer or header (query visible when it fits, truncated right); j/k/Up/Down change content; Enter activates selected palette action; Esc closes; no popup/mouse hits; `40x10` remains popup path (assert popup geometry used).
- `ide_fallback_footer_token_priority_keeps_files_back_hint`: 80x24/60x14 required tokens include Files/Back before optional tokens; 20-col fallback keeps Tab/Files/Acts per order; update golden footer token tests for 100x30/60x18/40x10 and fallback.
- PTY `tty_fullscreen_narrow_files_focus_footer_toggle_and_edit_entry`: 80x24 PTY: click footer Files, assert Files view; open file preview; type e edit mode observable; click Back/footer returns; terminal restored; update PTY `ide_rect` and old `[1/3]`/Tab expectations.

Run: `cargo test --locked -p polyorch-cli --bin polyorch ide_both_sidebar_collapsed_logs_and_main_zoom -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_layout -- --test-threads=1`
Expected: FAIL.

- [x] **Step 2: Implement layout/fallback/footer/tiny behavior**

Refactor `layout_areas` right-region rect computation so both Main/Logs are cleared before every branch and both zoom and rail paths produce disjoint rects. Add `last_non_files_focus` updates in `focus_pane`; preserve retained zoom in fallback; implement fallback Files focus Single view, 4-pane visibility/cycle, title indices; Compact `w>=64 && body_h>=5`, Stacked threshold 12; gate title button registration/collapse intercept to Ide and skip fallback stubs; add footer `Files`/`Back` hint with required token order (`Tab`, `Files`/`Back`, `Acts`, `?`, `q`) via `view.focus_files`; implement tiny Help/Palette fallback line/scroll/selection/activation with query+selected palette text and no mouse hits; update PTY helper and old tests per Migration Matrix.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_layout -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --bin polyorch ide_both_sidebar_collapsed_logs_and_main_zoom_rects_disjoint -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --bin polyorch ide_fallback -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --bin polyorch ide_tiny_help_palette_footer_fallback -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1`
Expected: PASS.

- [x] **Step 3: Commit**

```bash
git add crates/polyorch-cli/src/tui_layout.rs crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/tests/tui_exec.rs
git commit -s -m "fix(tui): fallback files view and layout rects"
```

---

### Task 4: Prompt errors, NewFile existence, adaptive Unsaved modal, all modal keys

**Files:**
- Modify: `crates/polyorch-core/src/fs.rs` (`path_exists_strict` + tests)
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (`App.modal_error`, `confirm_save_hit`/`confirm_discard_hit`, modal row/priority draw/wrappers, `modal_prompt`, `handle_confirm_key/mouse`, `handle_prompt_key`, global Ctrl-C/Ctrl-Z modal handling, `submit_file_prompt` validation order, Clean/Delete wording, footer tokens)
- Modify: `crates/polyorch-cli/tests/tui_exec.rs` (Clean prompt/conflict wording PTY expectations)
- Test: core fs tests; inline `tui_fullscreen.rs` tests

**Interfaces:**
- Consumes `FilePrompt`, `ConfirmKind`, `prompt_input`, `FsRoot::stat_strict`, existing prompt submit logic.
- Produces `FsRoot::path_exists_strict(&self, rel: &str) -> Result<bool>` (`Ok(true)` exists, `Ok(false)` only ENOENT, other errors Err); `App.modal_error: Option<String>`, `App.confirm_save_hit: Option<Rect>`, `App.confirm_discard_hit: Option<Rect>`; exact modal labels/key behavior from DESIGN; `confirm_save_hit`/`discard_hit` reset every draw; only Unsaved populates them; Delete/Clean buttons drawn at inner width >=23; popup/fallback row priority and modal_error clear lifecycle exact from DESIGN.

- [x] **Step 1: Write failing tests**

- `path_exists_strict_distinguishes_missing_exists_and_other_errors` (core fs): missing -> Ok(false); existing file/dir -> Ok(true); `"file/child"` where `file` is a regular file -> Err; empty/escape path error.
- `ide_new_file_prompt_duplicate_and_check_errors_stay_open_and_clear`: NewFile validation order: empty/invalid name -> `invalid file name`; protected name/path -> `protected state directory is read-only` before existence check; existing valid name -> prompt stays open, `modal_error`/rendered popup has `error:` + `file already exists`, no draft created; missing -> draft created; `cannot check file:` via ENOTDIR path; NewFolder/Rename validation/existing errors visible; tiny 20x4/10x3 footer/header shows `error:` first even when prompt would truncate; typing/Backspace/Ctrl-U/Esc/Ctrl-C clears error and respects open/close semantics; opening/switching modal clears old error.
- `ide_new_file_draft_exclusive_save_race_remains_guard`: prompt accepts missing name; external file created before first Ctrl-S -> exclusive save fails without overwrite, buffer retained; existing-target replacement test uses missing-named draft then create/replace flow; migrate old duplicate-draft test.
- `ide_unsaved_modal_adaptive_widths_buttons_and_hit_reset`: inner widths 33/32/25/24: full labels at 33, compact single-space at 32 and 25, text-only hint at 24; Delete/Clean buttons at 23 and hidden at 22; per-frame reset clears save/discard/cancel rects; only Unsaved has three rects; Delete/Clean have Cancel/Confirm only; mouse click Save/Discard/Cancel each separate fresh modal exercises correct action; clicking stale rect after switching modal does nothing.
- `ide_modal_error_rows_priority_and_clear_lifecycle`: popup inner heights 1/2/3 with error+prompt+buttons assert row priority (inner1 error > prompt; inner2 error+buttons; inner3 prompt rows + error + buttons); modal_error clears on open/switch/success/typing/Backspace/Ctrl-U/Esc/Ctrl-C/Unsaved save-discard-cancel; Ctrl-C while running cancels job first and modal/error remain.
- `ide_unsaved_modal_keys_visible_error_and_footer_hints`: dirty edit via Esc/Ctrl-E/selection; Unsaved prompt text and footer include `s/Enter save`; keys s/Enter save, d discard, Esc/Ctrl-C cancel, Y/N ignored; save conflict/error displays inside modal error row and keeps modal/buffer; cancel/discard/success clears error; repeat keys ignored.
- `ide_modal_modifier_discipline_and_clean_delete_prompt_wording`: Confirm Delete/Clean accept Y/Enter/N/Esc and reject Ctrl/Alt variants (Ctrl-Y/Ctrl-Enter/Ctrl-S/Ctrl-D/Ctrl-Z/Alt-Y); Prompt rejects Ctrl/Alt except Ctrl-U; Ctrl-Z ignored in Confirm/Prompt (not Suspend); Clean/Delete prompts exact `Y/Enter confirm, N/Esc cancel` wording; Clean check confirmation from all surfaces uses same copy.
- Migrate old modal/confirm/prompt tests per Migration Matrix.

Run: `cargo test --locked -p polyorch-core --lib path_exists_strict -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --bin polyorch ide_unsaved_modal -- --test-threads=1`
Expected: FAIL.

- [x] **Step 2: Implement core helper and modal changes**

Add `path_exists_strict` in `core/fs.rs` using strict parent/openat/fstatat with exact ENOENT classification; test. In `tui_fullscreen.rs`: implement single `modal_error` lifecycle/row priority and footer/header fallback error-first rendering; validate NewFile component/protected before `path_exists_strict`; implement adaptive Unsaved widths 33/25-32/<25, Delete/Clean button threshold 23, per-frame hit reset/kind gating; display confirm save-error in modal error row; add modal key matrices/Ctrl-C-running/Ctrl-Z/Ctrl-U semantics and clear lifecycle; update prompt copy/footer tokens/tests and PTY Clean/conflict expectations.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1`
Expected: PASS.

- [x] **Step 3: Commit**

```bash
git add crates/polyorch-core/src/fs.rs crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/tests/tui_exec.rs
git commit -s -m "fix(tui): modal prompts and adaptive unsaved controls"
```

---

### Task 5: StreamSource, stream/cancel/cleanup, execution disabled gate

**Files:**
- Modify: `crates/polyorch-cli/src/tui_exec.rs` (`StreamSource`/`StreamEvent`, scripted source tests, `read_bounded_lines`, worker wait helper, idle counter, stream error flush)
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (`RunningJob.rx: Option<Receiver<UiEvent>>`, force order, `run()` cleanup, draw/poll error test hooks, disabled gate across all execution paths, RunningJob test constructors)
- Test: `tui_exec.rs` unit tests; inline `tui_fullscreen.rs` tests; `tests/tui_exec.rs` PTY tests

**Interfaces:**
- Consumes `RunningJob`, `UiEvent`, `EventWriter`, `service_running`, `CancelAction`, `abort_active_child`, `run_stream_with_mode`, `App.disabled`, `start_execution`, `spawn_execution`.
- Produces `enum StreamEvent { Data(Vec<u8>), Eof, Pending }`, `trait StreamSource { fn poll_read(&mut self, timeout: Duration) -> io::Result<StreamEvent>; }` (outer Err is single poll/read error channel), production `FdStreamSource<R: Read + AsRawFd>` and cfg(test) `ScriptedStreamSource`; `read_bounded_lines<S: StreamSource>` emits final partial data once on EOF or outer Err; `enum StreamPoll { Item(StreamLine), Idle, Disconnected }` + `fn poll_stream_rx(rx: &mut Option<Receiver<StreamLine>>, rx_closed: &mut bool, timeout: Duration) -> StreamPoll`; `fn stream_idle_wait_step(bump: &mut impl FnMut(), sleep: &mut impl FnMut(Duration))` sleeps 20 ms and bumps `#[cfg(test)]` thread-local `IDLE_WAIT_COUNT`; `RunningJob.rx: Option<Receiver<UiEvent>>`; force order abort -> take/drop rx -> join; run error paths call abort; `debug_hook_enabled_with(name, debug_build, lookup)` + `debug_hook_enabled(name)` routing all `POLYORCH_TUI_TEST_*` checks (incl moved `POLYORCH_TUI_TEST_MOUSE_FAIL`) under `cfg!(debug_assertions)`; disabled gate all start paths; cancel allowed iff running (idle cancel `no running execution`, disabled gate only for Clean not Delete/Unsaved).

- [x] **Step 1: Write failing tests**

- `read_bounded_lines_emits_unterminated_final_line_once_eof_and_error` (tui_exec unit): script `Data(b"x"), Eof` emits one `"x"`; script `Data(b"y"), Err(...)` emits one `"y"` (and truncation marker where applicable); long line truncation preserved.
- `poll_stream_rx_idle_on_closed_receiver_and_increments_wait_counter`: closed receiver/rx_closed=true returns `Idle` without recv; fresh disconnected receiver sets rx_closed=true returns `Disconnected`; data returns Item; empty receiver times out.
- `stream_idle_wait_step_uses_backoff_and_thread_local_count`: helper called with closures records exactly one 20 ms sleep and one thread-local counter bump per Idle/Disconnected tick; single-thread isolation.
- `debug_env_hook_gate_is_disabled_when_not_debug`: debug_hook_enabled_with("X", false, |_| true) false; (true, |_| true) true; (true, |_| false) false; production passes cfg!(debug_assertions).
- `force_cancel_drops_receiver_before_join_without_deadlock` (tui_fullscreen unit): construct worker blocked on saturated UI channel with synthetic `RunningJob`/`CancelState` at force time; call `service_running`; assert it returns promptly, order abort -> receiver dropped -> join, status error set, no hang.
- `tty_fullscreen_draw_error_after_start_aborts_child_group` and `tty_fullscreen_poll_error_after_start_aborts_child_group`: start a long child with pid/temp marker, trigger draw/poll debug error hook; assert process exit 1, child group gone, terminal restored.
- `ide_execution_disabled_gate_blocks_all_start_paths_and_cancel_rules`: App disabled Some("CI"); palette and direct target/task starts, `PendingAction::ExecutionStart`, confirm Clean, `start_execution` all return `action disabled: CI`, no job, dirty edit does not open Unsaved when disabled; when a running job is present, `execution.cancel` remains enabled despite disabled.
- Migrate all `RunningJob` constructors to `rx: Some(rx)` and PTY timing expectations.

Run: `cargo test --locked -p polyorch-cli --bin polyorch read_bounded_lines_emits_unterminated_final_line_once_eof_and_error -- --test-threads=1`
Expected: FAIL.

- [x] **Step 2: Implement stream/cancel/cleanup/gate**

Implement StreamEvent Data/Eof/Pending + outer Err single flush (EOF and Err each emit partial once); implement poll_stream_rx/stream_idle_wait_step + thread-local IDLE_WAIT_COUNT + 20 ms wait; RunningJob.rx Option and force order abort -> drop rx -> join; route all POLYORCH_TUI_TEST_* checks through debug_hook_enabled_with; abort child all run error paths; disabled gate all start paths, cancel iff running, idle cancel no running execution, disabled gate only Clean; update tests/migrations.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_exec -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1`
Expected: PASS.

- [x] **Step 3: Commit**

```bash
git add crates/polyorch-cli/src/tui_exec.rs crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/tests/tui_exec.rs
git commit -s -m "fix(tui): harden streams cancel and execution gate"
```

---

### Task 6: Edit limits, read-only open, undo grouping, clean save, CRLF preview, width/cursor/scrollbar

**Files:**
- Modify: `crates/polyorch-cli/src/tui_edit.rs`
- Modify: `crates/polyorch-cli/src/tui_files.rs` (preview CRLF display strip)
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (edit key handlers, `save_current_edit`, `edit_content_width`/`main_content_width`, render/cursor/scroll geometry, mouse/scroll consumers)
- Test: unit tests in `tui_edit.rs`, `tui_files.rs`; inline `tui_fullscreen.rs`

**Interfaces:**
- Consumes `EditSession`, `EDIT_LIMIT_BYTES`, `FilePreview`, `preview_rows_for`, `edit_sanitized_rows`, `edit_cursor_visual_for`, `edit_total_rows`, `ensure_edit_cursor_visible`, `main_geometry`, `pane_scrollbar_geom`, `scroll_main_by`, `main_end`, `apply_scrollbar_top`.
- Produces: `EditSession::open` and non-new `EditSession::save` read-only stat check; `insert_char/insert_newline/insert_tab -> Result<(), &'static str>` enforcing serialized disk-EOL bytes leaving lines/cursor/dirty/undo/redo/grouping unchanged on Err; `EditSession` fields `undo: Vec<UndoEntry>, redo: Vec<UndoEntry>, insert_group_open: bool`, `UndoEntry { lines, cursor_row, cursor_col }`; `FileTree::preview` line strip; pure `edit_content_width(edit, inner)`/`main_content_width(app, inner)`; `edit_cursor_visual_for`/`edit_total_rows` include synthesized exact-width row; clean non-new `save_current_edit` no I/O (direct `EditSession::save` still writes); wheel-only edit scrollbar.

- [x] **Step 1: Write failing tests**

- `edit_open_rejects_read_only_0444_and_preserves_writable_modes`: 0444 Err `"file is read-only"`; 0644/0600/0755 open/edit/save preserve mode; replace old 0444 test per Migration Matrix.
- `edit_save_refuses_external_read_only_mode_after_open`: open 0644, externally chmod 0444, save -> Err `"file is read-only"`, bytes unchanged, dirty/buffer retained.
- `edit_insert_limit_counts_disk_eol_bytes_and_preserves_state`: CRLF file near `EDIT_LIMIT_BYTES` rejects char/newline/tab when disk bytes would exceed; error exact; lines/cursor/dirty/undo/redo/insert_group_open unchanged; LF boundary accepted.
- `edit_tab_insert_at_limit_is_atomic_single_undo_step`: Tab adds two spaces with one snapshot; near limit rejects atomically; one Ctrl-Z removes both when accepted.
- `edit_undo_groups_insertions_restores_cursor_and_redo`: contiguous typing one undo block; cursor move/newline/delete/Tab break blocks; undo/redo restore line content and cursor; Tab one step.
- `edit_undo_limits_enforced_with_cursor_moves_and_groups`: create many separated groups/cursor moves; assert 64 step and 1 MiB retained caps; migrate old one-char insert cap test.
- `file_preview_strips_crlf_display_suffix` (tui_files): `a\r\nb\r\n` -> display `["a","b",""]`; bytes/truncated/binary/invalid_utf8 unchanged; lone/mixed CR behavior unchanged.
- `ide_clean_save_skips_io_and_reports_no_changes`: open clean file, remove it via test-only std::fs; Ctrl-S -> status `no changes`, file remains absent; clean new draft first Ctrl-S still creates.
- `ide_edit_exact_width_cursor_visible_and_scrollbar_reserved_wheel_only`: exact-width line end cursor renders on synthesized next row; edit_total_rows/main_geometry/main_end/scroll_main_by/apply_scrollbar_top include synthesized total row; overflow reserves last column (wrap width-1), scrollbar not overwritten; wheel scrolls edit; drag/click does not start scroll_drag in Edit.
- Migrate `type_text` helpers to `Result` and update old edit/cursor tests.

Run: `cargo test --locked -p polyorch-cli --bin polyorch edit_insert_limit_counts_disk_eol_bytes -- --test-threads=1`
Expected: FAIL.

- [x] **Step 2: Implement edit/preview/width fixes**

Implement open/save read-only stat guard; byte_len/disk EOL checks with unchanged state on Err; UndoEntry/grouping/redo cursor fields + insert_tab/Err status wiring; clean non-new save early return only in save_current_edit; preview strip; pure edit_content_width/main_content_width and total-row helper incl synthesized row used by all render/cursor/scroll/scrollbar consumers; keep Edit mouse early-return wheel path; update type_text Result and tests/migrations.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_edit -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_files -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --bin polyorch ide_edit -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --bin polyorch ide_clean_save_skips_io_and_reports_no_changes -- --test-threads=1`
Expected: PASS.

- [x] **Step 3: Commit**

```bash
git add crates/polyorch-cli/src/tui_edit.rs crates/polyorch-cli/src/tui_files.rs crates/polyorch-cli/src/tui_fullscreen.rs
git commit -s -m "fix(tui): edit limits undo and width geometry"
```

---

### Task 7a: Read-only markers/enablement, protected scan, stat kinds, focus/Esc, sanitizer

**Files:**
- Modify: `crates/polyorch-cli/src/tui_files.rs` (`FileRow.read_only`, `is_read_only`, protected scan limits/errors, stat_strict kind checks)
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (`[ro]` marker, files.edit/main.edit enablement precedence, F2/Delete dispatch, outline_click focus_pane, Esc focus order)
- Modify: `crates/polyorch-cli/src/tui.rs` (sanitizer ranges)
- Test: `tui_files.rs`, `tui.rs` unit tests; inline `tui_fullscreen.rs`

**Interfaces:**
- Consumes `StrictDirEntry.mode`, `stat_strict`, `read_dir_strict`, `FILE_ENTRY_LIMIT`, `dispatch_action`, `focus_pane`.
- Produces `FileRow.read_only` mode-only for regular files; `FileTree::is_read_only(&self, rel) -> Result<bool, String>` protected OR current regular-file no-write-bit; stat Err `cannot check file: <reason>`; non-regular `file is not a regular file`; enablement order can_edit (preserve dry-run/frozen `editing disabled in this mode` vs `editing is off (Ctrl-E)`) -> protected -> read-only; protected scan exact order (depth -> remaining==0 -> read max_per_dir -> truncated -> entries > remaining -> non-UTF-8 -> recurse) constants 100_000/64/FILE_ENTRY_LIMIT exact errors; rename/delete stat_strict kind reject, ordinary 0444 allowed via parent; sanitizer exact ranges.

- [x] **Step 1: Write failing tests**

- `file_tree_marks_read_only_and_protected_priority`: ordinary 0444 file row.read_only true, 0644 false, directory 0555 row.read_only false, protected path is_read_only true regardless mode; is_read_only uses current stat.
- `ide_readonly_markers_precedence_and_early_disabled_errors`: Files renders `[ro]` for protected and 0444 files; palette/footer/Enter/click/key files.edit/main.edit errors: dry-run/frozen -> action disabled: editing disabled in this mode; gate off -> action disabled: editing is off (Ctrl-E); protected gate on -> action disabled: protected state directory is read-only; 0444 -> action disabled: file is read-only; 0644/0755 enabled; main.edit current stat Err -> action disabled: cannot check file: ...; non-regular reasons; stale mode caught by open/save.
- `file_tree_protected_scan_fails_closed_on_non_utf8_and_truncated_listing`: non-UTF-8 subdir containing .git refused exact non-UTF-8 error; custom ScanLimits { max_per_dir: 2 } listing 3 entries refused exact truncated error; exactly max_per_dir entries succeeds; protected state remains.
- `file_tree_protected_scan_enforces_entry_budget_depth_and_constants`: exact budget consumed succeeds, budget+1 raises entry-budget error before read; depth 63 ok / 64 depth error; production constants 100_000/64/2000 asserted; exact messages checked.
- `file_tree_rename_delete_use_stat_strict_and_reject_symlink_other`: symlink/Other/FIFO/direct row rejected; cached row kind swapped externally does not bypass stat check; protected descendant blocked.
- `ide_f2_delete_match_palette_gates_for_protected_and_readonly`: F2/Delete errors equal palette for protected/symlink/other; ordinary 0444 file rename/delete allowed via writable parent; protected fails before prompt; happy path works.
- `ide_outline_click_uses_focus_pane_bookkeeping`: all Outline click branches (section/action/action-group/reference/expander/blank inner row/background) update last_navigator/last_sidebar_focus; Tab Main Esc returns Workspace.
- `ide_esc_clears_focused_filter_first_all_panes`: both filters set; Esc clears files filter only in Files (workspace persists), workspace filter only in Workspace/Main/Logs (files persists); after clear follows Main-back/status precedence.
- `sanitize_escapes_extended_invisible_format_chars` (tui.rs tests): assert exact escape for every boundary U+00AD, U+180E, U+2060, U+FFF9/U+FFFA/U+FFFB, U+FE00/U+FE0F, U+E0100/U+E01EF plus existing ESC/C0/C1/bidi; allowed controls/tabs unchanged.
- Migrate protected raw status tests, `FileRow` constructors, old show-all tests.

Run: `cargo test --locked -p polyorch-cli --bin polyorch file_tree_protected_scan -- --test-threads=1`
Expected: FAIL.

- [x] **Step 2: Implement files/security/focus/sanitizer**

Add mode-only regular-file read_only/is_read_only; render [ro]; exact enablement order/lock wording/stat error mapping; route F2/Delete dispatch; exact scan order/limits/errors; stat_strict rename/delete allowing 0444 via parent; focus_pane all branches incl blank inner; focused-only Esc filter order; sanitizer ranges; update tests/migrations.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_files -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --bin polyorch sanitize_escapes_extended -- --test-threads=1`
Expected: PASS.

- [x] **Step 3: Commit**

```bash
git add crates/polyorch-cli/src/tui_files.rs crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/src/tui.rs
git commit -s -m "fix(tui): files read-only gates and protected scan"
```

---

### Task 7b: WriteOutcome, parent fsync, and save reconciliation

**Files:**
- Modify: `crates/polyorch-core/src/fs.rs` (`WriteOutcome`, `sync_parent_dir`, test failpoints/helpers, `create_file_exclusive`, `write_file_exact_mode`, tests)
- Modify: `crates/polyorch-cli/src/tui_edit.rs` (`save -> Result<WriteOutcome, String>`, pure `apply_save_result`, tests)
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (`save_current_edit`, pure `save_status_text`, tests)
- Test: core `fs::tests`; `tui_edit.rs`; inline `tui_fullscreen.rs`

**Interfaces:**
- Consumes `OwnedFd`, `finalize_replace`, `fchmod`, `sync_all`, `EditSession`, `save_current_edit`.
- Produces `pub enum WriteOutcome { Synced, DurabilityUnsupported, DurabilityUnconfirmed }`; `pub fn write_file_exact_mode(&self, rel, data, mode) -> Result<WriteOutcome>`; `pub fn create_file_exclusive(&self, rel, data, mode) -> Result<WriteOutcome>`; internal `sync_parent_dir(parent: &OwnedFd) -> io::Result<()>`; core-internal `#[cfg(test)]` thread-local parent-sync override/call counter, file-sync mode observer, pre-commit write failpoint; Linux mapping; file fchmod before sync_all; committed file never unlinked; `EditSession::save -> Result<WriteOutcome, String>` calls `pub(crate) fn apply_save_result(&mut self, outcome: WriteOutcome, rel: String, data: Vec<u8>)` updating rel/parent/name/new_file/dirty/original_bytes; fullscreen `pub(crate) fn save_status_text(rel: &str, outcome: WriteOutcome) -> String`; CLI tests pure on apply_save_result/save_status_text + real Synced save.

- [x] **Step 1: Write failing tests**

- `write_file_exact_mode_fchmod_before_sync_and_returns_synced`: use the test-only file-sync observer to capture the file mode at `sync_all`; assert the requested `mode & 0o777` is already set before sync, the returned outcome is `Synced`, the parent sync call count is 1, and final file mode is preserved.
- `write_file_exact_mode_maps_parent_sync_outcomes_and_records_calls`: parent sync override EINVAL/ENOTSUP/EOPNOTSUPP -> Ok(DurabilityUnsupported); EIO/EACCES -> Ok(DurabilityUnconfirmed); success -> Ok(Synced); calls count 1 each; file content replaced and mode preserved in all cases.
- `create_file_exclusive_maps_outcomes_keeps_unconfirmed_file_and_unlinks_precommit_partial`: success/unsupported/unconfirmed outcomes; unconfirmed leaves created file content; pre-commit write/sync failpoint -> Err and no file left.
- `edit_apply_save_result_reconciles_all_write_outcomes`: construct new-file and existing EditSession; call apply_save_result with Synced/DurabilityUnsupported/DurabilityUnconfirmed; assert rel/parent/name/new_file/dirty/original_bytes transitions; pre-commit Err keeps old state; real Synced save confirms disk content.
- `save_status_text_maps_three_outcomes`: save_status_text exact three strings; fullscreen Ctrl-S Synced displays first; confirm-unsaved continues pending after helper-mapped outcomes.
- Update existing fs tests for new return type; existing mode/atomic tests migrated.

Run: `cargo test --locked -p polyorch-core --lib write_file_exact_mode_maps_parent_sync_outcomes -- --test-threads=1`
Expected: FAIL.

- [x] **Step 2: Implement WriteOutcome/fsync/save reconciliation**

Reorder file ops: write, fchmod, sync_all; replace/rename; Linux parent fsync mapping; non-Linux DurabilityUnsupported; create/write unlink only on pre-commit Err; add core test hooks override/counter/mode observer/pre-commit failpoint reset per test; implement apply_save_result and save_status_text; change EditSession::save/fullscreen save_current_edit; update docs Task 8; migrate tests.

Run: `cargo test --locked -p polyorch-core --lib fs::tests -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_edit -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --bin polyorch edit_apply_save_result_reconciles_all_write_outcomes -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --bin polyorch save_status_text_maps_three_outcomes -- --test-threads=1`
Expected: PASS.

- [x] **Step 3: Commit**

```bash
git add crates/polyorch-core/src/fs.rs crates/polyorch-cli/src/tui_edit.rs crates/polyorch-cli/src/tui_fullscreen.rs
git commit -s -m "fix(fs): typed write outcomes and parent fsync"
```

---

### Task 8: Wrapper help/markers, Orca injectable guard, docs/evidence/D92 sync

**Files:**
- Modify: `polyorch.sh`, `scripts/check-entry.sh`, `crates/polyorch-cli/tests/tui_view.rs`
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (Orca helper/tests, help text, footer/status docs strings)
- Modify: `docs/derived/cli.md`, `docs/tutorials.md`, `docs/plans/tui-ide-layout/DESIGN.md`, `docs/plans/tui-ide-layout/PLAN.md`, `docs/governance/tui-ide-layout-evidence.md`, `docs/plans/README.md`, `.agents/memorys/decisions.md` (append D92 clarification under D93)
- Create: `docs/governance/tui-hardening-evidence.md` (skeleton; filled in Task 10)

**Interfaces:**
- Consumes `orca_file_link_guard_from_env`, `help_content`, wrapper help, `check-entry.sh` marker checks, `tui_view` markers, docs.
- Produces `orca_file_link_guard_from_vars(lookup: impl FnMut(&str) -> bool) -> bool`; production env wrapper preserves `var_os(k).is_some()` semantics; exact six marker test; Preview+Edit title guard tests with explicit app guard (no ambient env reads); exact wrapper/check-entry/tui_view marker strings `Actions group`, `Details action bar`, `Logs action bar`, `Clear l`, `default-visible dot directories`, `Files/Back`; `tui_view` reads `polyorch.sh` directly; docs/Orca/address/selector scope/D92 clarification updated; evidence skeleton with open real-Orca acceptance.

- [x] **Step 1: Write failing marker/tests**

- Update `scripts/check-entry.sh` required strings with the exact six markers and self-test fixture/missing-marker negative case; add `tui_wrapper_help_contains_required_hardening_markers` in `tui_view.rs` reading `polyorch.sh` and asserting exact strings; update `tui_contract_docs_match_implemented_markers` for new docs terms; add `tui_docs_forbid_stale_fallback_hidden_and_zero_width_claims` negative assertions.
- Add `ide_orca_guard_detection_uses_injected_six_markers`: lookup closure per each of six env names (`ORCA_TERMINAL_HANDLE`, `ORCA_PANE_KEY`, `ORCA_APP_VERSION`, `ORCA_VERSION`, `ORCA_USER_DATA`, `ORCA_WORKSPACE_ID`) returns true individually, all-false false, empty-value presence true via injected closure; production wrapper uses `std::env::var_os(k).is_some()`.
- Add `tui_docs_forbid_stale_fallback_hidden_and_zero_width_claims`: cli.md/tutorials/polyorch.sh assert absence of `Files hidden`, `fallback hides Files`, `zero display width`; all test App fixtures set `orca_file_link_guard=false` explicitly.
- Update `ide_orca_guard_renders_preview_and_edit_titles_with_compensated_width`: set `app.orca_file_link_guard = true` explicitly; assert Files labels, Preview title, Edit title guarded; assert U+2800 width accounted as one cell and no double-width expansion; update all existing tests/App fixtures to not read ambient env (set guard false explicitly in constructors/helpers).
Run: `bash scripts/check-entry.sh`
Expected: FAIL on new markers (valid red step).

Run: `cargo test --locked -p polyorch-cli --test tui_view -- --test-threads=1`
Expected: FAIL on missing new doc/wrapper markers (valid red step).

- [x] **Step 2: Implement help/Orca/docs/evidence sync**

Update wrapper help/marker gates/self-test fixture to exact strings; update `tui_view` markers + stale-claim negative assertions; refactor Orca injection/all six markers; set every test App fixture guard=false explicitly; update docs/help/footer for all behavior changes; mark D86 stale sections historical; update Orca one-cell/Preview+Edit/six markers; scope `target:<id>` prose to TUI execution prose lines in cli/tutorials/plans/evidence and D92 `decisions.md:1363,1381` (leave grammar lines untouched); update stale `Files hidden`/`zero display width` text; append D92 clarification under D93; annotate historical `#[ignore]` row corrected + exact predicate; evidence skeleton acceptance matrix/open real Orca GUI; README D93 wording. Run `bash scripts/check-entry.sh --self-test` as part of verification.

Run: `bash scripts/check-entry.sh`
Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
Run: `cargo test --locked -p polyorch-cli --test tui_view -- --test-threads=1`
Expected: PASS.

- [x] **Step 3: Sync generated layers and commit**

```bash
python3 scripts/decisions_archive.py --write-index
python3 scripts/context-budget-check.py --write
python3 scripts/agents/agents-cli.py sync
git add polyorch.sh scripts/check-entry.sh crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/tests/tui_view.rs docs/derived/cli.md docs/tutorials.md docs/plans/tui-ide-layout/DESIGN.md docs/plans/tui-ide-layout/PLAN.md docs/governance/tui-ide-layout-evidence.md docs/plans/README.md docs/governance/tui-hardening-evidence.md .agents/memorys/decisions.md .agents/memorys/decisions/INDEX.md AGENTS.md docs/governance/CONTEXT-BUDGET.md
git commit -s -m "docs(tui): sync help docs orca claims and evidence"
```

---

### Task 9: Split terminal module and move fullscreen tests

**Files:**
- Create: `crates/polyorch-cli/src/tui_terminal.rs`
- Create: `crates/polyorch-cli/src/tui_fullscreen/tests.rs`
- Modify: `crates/polyorch-cli/src/main.rs` (`mod tui_terminal;`)
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (remove moved terminal items; replace inline tests with `#[cfg(test)] mod tests;`)

**Interfaces:**
- Moves exact terminal items: `TERMINATE_REQUESTED`, `PANIC_ACTIVE/PANIC_RAW/PANIC_ALT/PANIC_MOUSE`, `PANIC_HOOK`, `ORIGINAL_TERMIOS`, `SUSPEND_REQUESTED`, `IS_UI_THREAD`, `TERM_*`, `MOUSE_*`, `TerminalOps`, `RealOps`, `write_stdout`, `TerminalSession` + Drop, `emergency_restore`, `install_panic_hook`, `request_terminate`, `request_suspend`, `SignalGuard` (unix/non-unix), `SuspendOutcome`, `perform_suspend`, `report_suspend_error`. Make moved items `pub(crate)` for production use by `event_loop`/`run` (e.g. `TERMINATE_REQUESTED`, `SUSPEND_REQUESTED`, `IS_UI_THREAD`, `install_panic_hook`, `SignalGuard`, `TerminalSession`, `RealOps`, `SuspendOutcome`, `perform_suspend`, `report_suspend_error`) and tests; dependencies only `tui::sanitize_terminal_text` and `tui_exec::signal_active_child`; no App/draw/event loop. `event_loop`, `poll_event`, `should_redraw`, `run` stay fullscreen; terminal tests import `crate::tui_terminal::*`.

- [x] **Step 1: Record baseline immediately before move**

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1 > /tmp/opencode/tui-before.log 2>&1; grep -oE '[0-9]+ passed' /tmp/opencode/tui-before.log | head -1 | tee /tmp/opencode/tui-before.count`
Expected: PASS; `/tmp/opencode/tui-before.count` contains the exact passed count (includes Tasks 1-8 additions; not old 123).

- [x] **Step 2: Move terminal code and tests mechanically**

Create `tui_terminal.rs` with moved items and imports; create `tui_fullscreen/tests.rs` moving the entire inline tests module body; replace inline module with `#[cfg(test)] mod tests;`; fix imports/visibility (`crate::tui_terminal::*` where needed); no behavior changes.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1 > /tmp/opencode/tui-after.log 2>&1; grep -oE '[0-9]+ passed' /tmp/opencode/tui-after.log | head -1 > /tmp/opencode/tui-after.count; test "$(cat /tmp/opencode/tui-before.count)" = "$(cat /tmp/opencode/tui-after.count)"`
Expected: PASS with exact passed count equal to baseline; 0 failed/ignored.

- [x] **Step 3: Commit**

```bash
git add crates/polyorch-cli/src/tui_terminal.rs crates/polyorch-cli/src/tui_fullscreen/tests.rs crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/src/main.rs
git commit -s -m "refactor(tui): split terminal module and move tests"
```

---

### Task 10: Final gates, complete negative-proof matrix, acceptance evidence, handoff

**Files:**
- Create/modify: `docs/governance/tui-hardening-evidence.md` (full acceptance/proof matrix, real-Orca open item)
- Modify: `docs/plans/tui-hardening/DESIGN.md` (final verification status), `docs/plans/tui-hardening/PLAN.md` (checkboxes/final verification notes), `docs/plans/README.md` (implemented locally status). Do not edit `.agents/memorys/decisions.md` in Task 10; D93 is already recorded. Audit hook sources include `tui_fullscreen.rs`, `tui_exec.rs`, and moved `tui_terminal.rs`.
- Test: full gate chain; negative proofs; generated-layer sync

**Interfaces:**
- Consumes all Tasks 1a-9; produces final evidence and verified workspace state.

- [x] **Step 1: Run full gate chain (fail-fast, logs under `/tmp/opencode`)**

Run:
```bash
set -euo pipefail
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
bash scripts/check.sh --strict
for lane in fast msrv integration security system perf; do
  bash scripts/ci/run-lane.sh "$lane"
done
cargo build --locked -p polyorch-cli --bin polyorch
stat -c '%y' target/debug/polyorch
```
Expected: all rc=0; `check.sh --strict` output `fail=0`; six lanes PASS; debug binary timestamp newer than source changes; record exact test totals/groups, lane results, and every Acceptance and Test Coverage Matrix row with pass/command/evidence in `docs/governance/tui-hardening-evidence.md`.

- [x] **Step 2: Run exact repo checks and all negative proofs**

Repo checks:
```bash
git diff --quiet 59b446c..HEAD -- Cargo.toml Cargo.lock
test "$(git diff 59b446c..HEAD -- '*.rs' | grep '^+' | grep -c '#\[ignore\]' || true)" -eq 0
git grep -n 'POLYORCH_TUI_TEST' -- crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/src/tui_exec.rs crates/polyorch-cli/src/tui_terminal.rs
```
Expected: first rc=0; second rc=0 (zero added ignores); every grep hit goes through `debug_hook_enabled`/`debug_hook_enabled_with` or is a `#[cfg(test)]`-only test hook; `debug_env_hook_gate_is_disabled_when_not_debug` covers the gate automatically.

Plant each mutation, run exact command, record non-zero red, restore committed source, rerun green (document all in evidence):
- remove `bare_key_allowed` check -> `ide_normal_ctrl_and_alt_bare_keys_do_not_dispatch`
- direct `c` bypass Clean -> `ide_direct_c_clean_requires_confirmation_and_cancel_invalidates`
- dispatch error prefix removal -> `ide_dispatch_disabled_errors_use_action_disabled_prefix`
- remove Confirm/Prompt CTRL/ALT guard -> `ide_modal_modifier_discipline_and_clean_delete_prompt_wording`
- `target_verb_enabled` returns Ok on Unknown -> `ide_capability_unknown_fails_closed_on_all_surfaces`
- skip clearing capabilities on batch load Err -> `ide_capability_batch_error_clears_stale_known_entries`
- skip explicit selection/refresh capability retry -> `ide_capability_retries_once_on_explicit_selection_and_refresh_not_draw`
- make `target_capabilities` load config per target -> `target_capabilities_batch_maps_mixed_targets_and_reads_config_once`
- break refresh batch hydration -> `ide_refresh_hydrates_expanded_targets_from_batch_map`
- restore overlap/rail rect branch -> `ide_both_sidebar_collapsed_logs_and_main_zoom_rects_disjoint`
- disable footer `Files`/`Back` toggle -> `ide_fallback_focus_files_footer_toggle_and_previous_pane`
- break tiny fallback -> `ide_tiny_help_palette_footer_fallback`
- clear retained zoom/re-enable fallback stub intercept -> `ide_fallback_ignores_retained_collapse_stub_buttons_and_preserves_zoom`
- hide prompt error -> `ide_new_file_prompt_duplicate_and_check_errors_stay_open_and_clear`
- break modal error row priority/clear lifecycle -> `ide_modal_error_rows_priority_and_clear_lifecycle`
- remove NewFile existence check -> `ide_new_file_prompt_duplicate_and_check_errors_stay_open_and_clear`
- revert Unsaved width thresholds -> `ide_unsaved_modal_adaptive_widths_buttons_and_hit_reset`
- hide Unsaved modal error row -> `ide_unsaved_modal_keys_visible_error_and_footer_hints`
- reintroduce duplicate EOF/post-loop send -> `read_bounded_lines_emits_unterminated_final_line_once_eof_and_error`
- remove idle wait/backoff/counter -> `poll_stream_rx_idle_on_closed_receiver_and_increments_wait_counter` and `stream_idle_wait_step_uses_backoff_and_thread_local_count`
- reverse force order / keep receiver -> `force_cancel_drops_receiver_before_join_without_deadlock`
- remove draw cleanup abort -> `tty_fullscreen_draw_error_after_start_aborts_child_group`
- remove poll cleanup abort -> `tty_fullscreen_poll_error_after_start_aborts_child_group`
- remove debug-build gate from debug hook helper -> `debug_env_hook_gate_is_disabled_when_not_debug`
- remove disabled gate / allow cancel restriction -> `ide_execution_disabled_gate_blocks_all_start_paths_and_cancel_rules`
- remove edit limit check -> `edit_insert_limit_counts_disk_eol_bytes_and_preserves_state`
- remove save-side read-only re-stat -> `edit_save_refuses_external_read_only_mode_after_open`
- remove edit open read-only guard -> `edit_open_rejects_read_only_0444_and_preserves_writable_modes`
- break undo 64/1MiB caps -> `edit_undo_limits_enforced_with_cursor_moves_and_groups`
- break undo grouping/Tab snapshot -> `edit_undo_groups_insertions_restores_cursor_and_redo` / `edit_tab_insert_at_limit_is_atomic_single_undo_step`
- remove CRLF strip -> `file_preview_strips_crlf_display_suffix`
- break edit width reservation/cursor row -> `ide_edit_exact_width_cursor_visible_and_scrollbar_reserved_wheel_only`
- skip non-UTF8/truncated fail-closed -> `file_tree_protected_scan_fails_closed_on_non_utf8_and_truncated_listing`
- ignore protected-scan budget/depth -> `file_tree_protected_scan_enforces_entry_budget_depth_and_constants`
- bypass stat_strict current-kind check in rename/delete -> `file_tree_rename_delete_use_stat_strict_and_reject_symlink_other`
- remove F2/Delete dispatch parity gate -> `ide_f2_delete_match_palette_gates_for_protected_and_readonly`
- use direct `app.focus` instead of focus_pane in outline click -> `ide_outline_click_uses_focus_pane_bookkeeping`
- restore global workspace-first Esc filter order -> `ide_esc_clears_focused_filter_first_all_panes`
- break read-only precedence -> `ide_readonly_markers_precedence_and_early_disabled_errors`
- remove sanitizer range -> `sanitize_escapes_extended_invisible_format_chars`
- map `write_file_exact_mode` parent fsync error to Err -> `write_file_exact_mode_maps_parent_sync_outcomes_and_records_calls`
- map `create_file_exclusive` unconfirmed to Err/unlink -> `create_file_exclusive_maps_outcomes_keeps_unconfirmed_file_and_unlinks_precommit_partial`
- break `apply_save_result` state transitions -> `edit_apply_save_result_reconciles_all_write_outcomes`
- break `save_status_text` mapping -> `save_status_text_maps_three_outcomes`
- remove Orca injectable lookup/markers -> `ide_orca_guard_detection_uses_injected_six_markers`
- remove wrapper marker -> `tui_wrapper_help_contains_required_hardening_markers` and `bash scripts/check-entry.sh`
- remove docs marker -> `tui_contract_docs_match_implemented_markers`
- leave stale `Files hidden`/`zero display width` text -> `tui_docs_forbid_stale_fallback_hidden_and_zero_width_claims`

Expected: every planted mutation observed red (non-zero test/gate), restored green; evidence records mutation, exact command, redness, restore, greenness.

- [x] **Step 3: Sync generated layers, update plan/README, final gate**

Run:
```bash
python3 scripts/decisions_archive.py --write-index
python3 scripts/context-budget-check.py --write
python3 scripts/agents/agents-cli.py sync
bash scripts/check.sh --strict
```
Update all checkboxes and verification notes in `PLAN.md`; update `docs/plans/README.md` row to implemented locally with evidence link; keep real Orca GUI acceptance as explicit open item; no push/public release/remote CI claim.

- [x] **Step 4: Commit**

```bash
git add docs/governance/tui-hardening-evidence.md docs/plans/tui-hardening/DESIGN.md docs/plans/tui-hardening/PLAN.md docs/plans/README.md .agents/memorys/decisions/INDEX.md AGENTS.md docs/governance/CONTEXT-BUDGET.md
git commit -s -m "test(tui): add hardening evidence and final verification"
```

## Final Verification (2026-12-24)

- `cargo fmt --all -- --check` rc=0; `cargo clippy --workspace --all-targets --locked -- -D warnings` rc=0.
- `cargo test --workspace --locked` rc=0: 50 groups, 596 passed, 0 failed, 0 ignored.
- `bash scripts/check.sh --strict` rc=0: `ok=38 skip=0 optional_skip=0 fail=0`.
- Six CI lanes (`fast`, `msrv`, `integration`, `security`, `system`, `perf`) all rc=0.
- `cargo build --locked -p polyorch-cli --bin polyorch` rc=0; debug binary rebuilt.
- Exact checks: `git diff --quiet 59b446c..HEAD -- Cargo.toml Cargo.lock` rc=0; added
  `#[ignore]` count 0; all 50 negative-proof mutations observed red then restored green.
- Task 9 `tui_fullscreen` count preserved 162/162; Task 10 evidence and proof matrix in
  [`../../governance/tui-hardening-evidence.md`](../../governance/tui-hardening-evidence.md).
