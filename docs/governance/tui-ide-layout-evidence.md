# TUI IDE Layout Evidence

> Plan: [`../plans/tui-ide-layout/PLAN.md`](../plans/tui-ide-layout/PLAN.md)
> Design: [`../plans/tui-ide-layout/DESIGN.md`](../plans/tui-ide-layout/DESIGN.md)
> Decisions: D86/D87/D88/D89/D90/D91/D92 (layout, panel-response, collapse/zoom, hidden directories, Details/Logs action bars, target Actions group; `.agents/memorys/decisions.md`)
> Scope: implemented locally on branch `next` (no push, public release, or remote CI claim).

## Implemented Surface

- Strict bounded core primitives in `crates/polyorch-core/src/fs.rs` (`read_dir_strict`,
  `read_file_bounded`, `stat_strict`, `create_file_exclusive`, `write_file_exact_mode`,
  `rename_noreplace`, `mkdir_strict`, `remove_strict`, `remove_dir_all_strict`) with
  no-symlink `openat2` and forced fallback tests.
- Pure layout state/geometry in `crates/polyorch-cli/src/tui_layout.rs`; Files model,
  preview, protected-directory checks and mutations in
  `crates/polyorch-cli/src/tui_files.rs`; bounded split/join edit session in
  `crates/polyorch-cli/src/tui_edit.rs`.
- Four-pane IDE integration in `crates/polyorch-cli/src/tui_fullscreen.rs`:
  Workspace + Files sidebar, context Main (Details/preview/edit), Logs below Main;
  region-preserving maximize/collapse; `Ctrl-E` edit gate default off; `Show all`;
  protected `.git`/`.polyorch`/`.pixi` view-only; delete/rename/unsaved guards; strict
  `FsRoot` writes only; sanitize-first render and cursor mapping; preview cache; tiny
  modal fallback; final keymap, execution context, palette/footer/help parity; mouse and
  scrollbar drag cancellation matrix.
- `workspace_root(flags)` in `crates/polyorch-cli/src/main.rs` shared by TUI App and
  manifest resolution.
- PTY migration and five IDE PTY scenarios in `crates/polyorch-cli/tests/tui_exec.rs`
  (resize-aware screen parser, local `ide_rect`), doc marker migration in
  `crates/polyorch-cli/tests/tui_view.rs`, wrapper/in-app help, and product docs.
- D89 hidden-directory display: Files shows leading-dot directories such as `.pixi`,
  `.polyorch`, and `.git` by default (protected dirs stay read-only); hidden dotfiles
  still require `Show all`. Covered by `tui_files` and `ide_show_all_*` tests.
- D90 Details action bar: fixed one-row buttons derived from `ACTIONS` (target
  Build/Test/Pack/Run/Clean, task Run, running Cancel; compact `[b]` fallback); mouse
  click and Left/Right focus + Enter + Esc precedence; disabled reasons and Clean
  confirmation reuse existing paths; scroll content/scrollbar geometry reserves the bar
  row; no Configure button (no v1 configure execution verb). Covered by
  `ide_details_action_bar_mouse_keyboard_clean_and_compact`,
  `ide_details_action_bar_selection_matrix_running_disabled_and_cancel`, and
  `tty_fullscreen_details_actions_mouse_clean_and_keyboard_build`.
- D91 Logs action bar: fixed one-row `[Clear l] [Follow f] [Wrap w] [Top g] [Bottom G]`
  (compact `[l] [f] [w] [g] [G]`), mouse + Left/Right focus + Enter + Esc, direct
  `l`/`g`/`G` keys, disabled reasons when empty, view-only clear (keeps `.polyorch/runs`
  artifacts), and reserved viewport/scrollbar/drag geometry. Covered by
  `ide_logs_action_bar_mouse_keyboard_clear_follow_wrap_top_bottom_and_compact` and
  `tty_fullscreen_logs_actions_mouse_clear_wrap_and_focus`.
- D92 Workspace target `Actions` group (A+C): semantic tree plus default-collapsed
  `Actions` group per target with five verbs (`ActionGroup`/`TargetAction` rows);
  `describe` exposes additive `verbs` capability from adapter cards (process per-verb
  manifest tables); unsupported verbs render `(disabled)`, report
  `action disabled: <reason>`, and stay blocked for Palette/footer/keys; selecting an
  action row keeps parent target Details and highlights its action-bar button; Enter or
  mouse click runs `target:<id>` with verb `<verb>` with existing Clean confirmation/guards; direct
  `b/t/p/r/c` still act on the parent target; target-level state stays on parent row.
  Covered by `ide_target_actions_group_tree_selection_capability_and_mouse`,
  `tty_fullscreen_target_actions_group_keyboard_mouse_and_capability`, and
  `describe_target_reports_supported_verbs`.
- D88 panel-level controls: per-pane collapse stubs (`PanelState.collapsed`), 1-col W/F
  sidebar recovery rail, temporary `zoomed` state with `z` toggle, `h` fold/expand,
  `Enter`/`Space` on focused stubs, clickable title buttons `[▾/▸]`/`[□/▣]` (Main zoom
  only), Main collapse refusal, Action Palette commands, and `zoom:` status suffix;
  double-click Files file rows to preview in Main (500 ms threshold; in-TUI, no
  external tools); optional Orca host-link guard (one-cell U+2800 blank guard on file labels and
  Preview/Edit titles whose layout accounts for that cell, only when any of the six markers
  ORCA_TERMINAL_HANDLE/ORCA_PANE_KEY/ORCA_APP_VERSION/ORCA_VERSION/ORCA_USER_DATA/ORCA_WORKSPACE_ID is present);
  `Ctrl-B`/`Ctrl-J`/`+`/`_` removed from primary keymap.

## Positive Verification Commands

```bash
cargo test --locked -p polyorch-core --lib fs::tests -- --test-threads=1
cargo test --locked -p polyorch-cli --bin polyorch tui_layout -- --test-threads=1
cargo test --locked -p polyorch-cli --bin polyorch tui_files -- --test-threads=1
cargo test --locked -p polyorch-cli --bin polyorch tui_edit -- --test-threads=1
cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1
cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1
cargo test --locked -p polyorch-cli --test tui_view -- --test-threads=1
bash scripts/check-entry.sh --self-test
bash scripts/check-entry.sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
bash scripts/check.sh --strict
```

Observed 2026-12-23/24 (local host):

- `cargo test --workspace --locked`: rc=0; 533 passed, 0 failed, 0 ignored (50 result
  groups, 2026-12-24).
- `tui_fullscreen` unit tests: 123 passed (including all Task 4/5 `ide_*`, keymap,
  mouse/modal/title-button/stub/rail, Details/Logs action bars, target Actions group,
  footer/status/palette, help/no-mouse tests).
- `tui_layout` 13 passed; `tui_files` 12 passed; `tui_edit` 12 passed.
- `tui_exec`: 65 passed (existing PTY/unit contract plus
  `tty_fullscreen_ide_layout_navigation_preview_mouse_and_toggles`,
  `tty_fullscreen_edit_save_new_rename_delete_and_unsaved_guard`,
  `tty_fullscreen_frozen_edit_lock_and_no_mouse_tiny_modal_fallback`,
  `tty_fullscreen_resize_ide_compact_back_focus_and_single_tab_cycle`,
  `tty_fullscreen_relative_and_symlinked_manifest_root`,
  `tty_fullscreen_files_mouse_expand_collapse`,
  `tty_fullscreen_files_double_click_opens_preview_in_main`,
  `tty_fullscreen_details_actions_mouse_clean_and_keyboard_build`,
  `tty_fullscreen_logs_actions_mouse_clear_wrap_and_focus`,
  `tty_fullscreen_target_actions_group_keyboard_mouse_and_capability`).
- `tui_view`: 5 passed; `bash scripts/check-entry.sh` and `--self-test` rc=0.
- `cargo fmt --all -- --check` rc=0; `cargo clippy --workspace --all-targets --locked
  -- -D warnings` rc=0.
- `bash scripts/check.sh --strict`: rc=0; `ok=38 skip=0 optional_skip=0 fail=0`
  (2026-12-24, after D88 docs/memory sync).
- Six CI lanes (`fast`, `msrv`, `integration`, `security`, `system`, `perf`):
  each rc=0 (2026-12-24).

## Negative Proofs (plant -> observe red -> restore -> observe green)

Each proof below edited a committed source file, ran the exact command, observed a
non-zero test result, restored with `git checkout -- <file>`, and reran green. Logs
captured locally under `/tmp/opencode/proofs.log`, `/tmp/opencode/p4b-*.log`, and
`/tmp/opencode/p14-*.log`.

| Rule | Plant mutation | Exact command | Red | Green |
| :--- | :--- | :--- | :--- | :--- |
| strict paths/fallback | `RESOLVE_NO_SYMLINKS` `0x04` -> `0x00` in `core/src/fs.rs` | `cargo test --locked -p polyorch-core --lib fs::tests::strict_paths_reject_intermediate_relative_and_absolute_and_leaf_symlinks -- --exact` | rc=101, 0 passed/1 failed | rc=0, 1 passed |
| bounded prefix/FIFO/truncated | `read_file_bounded` `truncated = data.len() > limit` -> `false` | `cargo test --locked -p polyorch-core --lib fs::tests::read_file_bounded_returns_prefix_truncated_and_rejects_fifo_other_and_growth -- --exact` | rc=101, 0/1 failed | rc=0 |
| escaped non-UTF8 names | `escape_name` `\xNN` formatter -> constant `\x00` | `cargo test --locked -p polyorch-core --lib fs::tests::read_dir_strict_stops_at_limit_and_escapes_non_utf8_names_without_collision -- --exact` | rc=101, 0/1 failed | rc=0 |
| exclusive create | remove `O_EXCL` from `create_file_exclusive` | `cargo test --locked -p polyorch-core --lib fs::tests::create_file_exclusive_refuses_existing_atomically -- --exact` | rc=101, 0/1 failed | rc=0 |
| exact mode | second `fchmod(..., mode & 0o777)` -> `mode` in `write_file_exact_mode` | `cargo test --locked -p polyorch-core --lib fs::tests::write_file_exact_mode_preserves_0444_0600_0755_and_strips_special_bits -- --exact` | rc=101, 0/1 failed | rc=0 |
| no-replace rename | `SYS_renameat2` -> `SYS_renameat` in `rename_noreplace` | `cargo test --locked -p polyorch-core --lib fs::tests::rename_noreplace_refuses_existing_files_and_dirs_without_replace_fallback -- --exact` | rc=101, 0/1 failed | rc=0 |
| protected ancestor/nested dirs | `is_protected_path` predicate -> `false` | `cargo test --locked -p polyorch-cli --bin polyorch tui_files -- --test-threads=1` | rc=101, 3 failed | rc=0, 12 passed |
| new draft/EOL/UTF8/mode | `EditSession::new_file` `new_file: true` -> `false` | `cargo test --locked -p polyorch-cli --bin polyorch tui_edit -- --test-threads=1` | rc=101, 3 failed | rc=0, 12 passed |
| edit gates & mode locks | `can_edit` gate check -> always `Ok(())` | `cargo test --locked -p polyorch-cli --bin polyorch ide_edit_gate_ -- --test-threads=1` | rc=101, 1 failed | rc=0, 2 passed |
| sanitizer | preview `sanitize_terminal_text(line)` -> `line.clone()` | `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::sanitize_preview_edit_and_filename_render_controls -- --test-threads=1` | rc=101, 0/1 failed | rc=0 |
| guard save conflict | conflict byte check -> `if false` in `EditSession::save` | `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::ide_guard_save_conflict_retains_buffer_and_modal -- --test-threads=1` | rc=101, 0/1 failed | rc=0 |
| root helper | `workspace_root` returns manifest file path instead of parent | `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::ide_workspace_root_matches_relative_positional_and_symlinked_manifest -- --test-threads=1` | rc=101, 0/1 failed | rc=0 |
| layout geometry/stubs/rail/zoom | Workspace height `55%` -> `50%` | `cargo test --locked -p polyorch-cli --bin polyorch tui_layout -- --test-threads=1` | rc=101, 3 failed | rc=0, 13 passed |
| panel-level title buttons/stubs/rail/Main rule | Main collapse guard -> `false` in palette enablement | `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::ide_title_buttons_stubs_rail_and_zoom_mouse_controls -- --test-threads=1` | rc=101, 0/1 failed | rc=0, 1 passed |
| repeat policy | `repeat_allowed` kind check -> always true | `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::repeat_normal_commands_ignored_nav_repeat_allowed_modals_ignore_repeat_edit_text_repeat -- --test-threads=1` | rc=101, 0/1 failed | rc=0 |
| execution context sharing | `execution_context` focus check -> always true | `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::execution_context_focus_and_selection_verb_reasons_shared_by_keys_palette_footer -- --test-threads=1` | rc=101, 0/1 failed | rc=0 |
| Details action bar height | `details_action_bar_height` -> 0 | `cargo test --locked -p polyorch-cli --bin polyorch ide_details_action_bar -- --test-threads=1` | rc=101, 0/2 failed | rc=0, 2 passed |
| Logs clear action | `clear_logs` body -> no-op (`logs.clear()` removed) | `cargo test --locked -p polyorch-cli --bin polyorch ide_logs_action_bar -- --test-threads=1` | rc=101, 0/1 failed | rc=0, 1 passed |
| Target verb capability | `target_verb_enabled` -> always `Ok(())` | `cargo test --locked -p polyorch-cli --bin polyorch ide_target_actions_group_tree_selection_capability_and_mouse -- --test-threads=1` | rc=101, 0/1 failed | rc=0, 1 passed |
| wrapper help contract | replace `pane zoom` with `pane z` in `polyorch.sh` | `bash scripts/check-entry.sh` | rc=1 (`FAIL tui-help-content (missing: pane zoom)`) | rc=0 |
| no new dependency | `git diff --quiet 4371be2..HEAD -- Cargo.toml Cargo.lock` | expect 0 | n/a | rc=0 |
| no new `#[ignore]` | **Corrected 2026-12-24:** historical predicate `git diff 4371be2..HEAD -- '*.rs' \| grep '^+' \| grep -q '#\[ignore\]'` was ineffective (the `&& exit 1 \|\| echo ok` shell form could emit ok); exact predicate is `test "$(git diff 59b446c..HEAD -- '*.rs' \| grep '^+' \| grep -c '#\[ignore\]' \|\| true)" -eq 0` | expect rc=0 | n/a | see `docs/governance/tui-hardening-evidence.md` |

## Orca Host-Link Guard Acceptance (2026-12-24)

The Orca terminal host intercepts clicks on path-like tokens before application mouse
reporting; the TUI prepends a one-cell blank braille-cell guard `U+2800` to Files row
labels and uses it in Preview and Edit titles when any of the six Orca markers is
present (`ORCA_TERMINAL_HANDLE`, `ORCA_PANE_KEY`, `ORCA_APP_VERSION`, `ORCA_VERSION`,
`ORCA_USER_DATA`, `ORCA_WORKSPACE_ID`); layout accounts for that one cell.
Automated acceptance performed:

- `ide_orca_file_link_guard_keeps_file_labels_clickable`: asserts guard rendering for
  `a.txt`, `pixi.toml`, `polyorch.lock`, `CMakeLists.txt`, `Makefile`, normalized off
  for non-Orca terminals, and guarded `Preview:` title.
- PTY raw-output check on rebuilt `target/debug/polyorch` under `ORCA_USER_DATA=true`
  confirmed `U+2800` precedes each of those five labels.
- Local Orca path parser (mobile-web frontend asset, 2026-12-24) fed the rendered Files
  and Preview rows returned `links=0`, `guesses=0`, `repoRootGuesses=0` for every tested
  file type, so `M0` falls through to the mouse `terminal-input` protocol instead of
  `terminal-file-tap`.
- `target/debug/polyorch` rebuilt 2026-12-24 10:51; `./polyorch.sh tui` resolves it first.

## Proof Coverage Notes

- `--dry-run` full-screen is line-mode gated by D80; App-unit tests cover the dry-run
  edit lock and palette/footer refusal; PTY covers the `--frozen` lock.
- Privacy canary test (`ide_preview_edit_content_privacy_canary_not_in_logs_status_events_provenance`)
  verifies selected file contents are absent from logs/status/events/provenance; preview/edit
  rendering sanitizer proofs cover raw controls/bidi in preview, editor, and filenames.
- `git diff 4371be2..HEAD -- Cargo.toml Cargo.lock` remains empty; no dependencies added.
- D88 proof P11/P14/P17 logs captured locally under `/tmp/opencode/p11B-*`,
  `/tmp/opencode/p14B-*`, and `/tmp/opencode/p17-*` (planted -> red -> restored ->
  green; restored from pre-mutation backups because D88 changes were uncommitted during
  the proof run).
