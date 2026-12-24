# TUI IDE Layout Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use parallel-subagent-delivery (recommended, for multi-task dispatch) or executing-plans (inline) to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the three-column TUI with the adjudicated IDE workbench: Workspace over Files, context-driven Main (Details / file preview / edit), bottom Logs, explicit Show all and Edit gates, protected state dirs, region-preserving collapse/maximize, and complete file operations with bounded, conflict-safe editing.

**Architecture:** Add strict append-only FsRoot primitives first (Task 0), then pure layout (`tui_layout.rs`), FsRoot-backed files model (`tui_files.rs`), bounded edit session (`tui_edit.rs`), and `tui_fullscreen.rs` state/render/modals/input/mouse/footer. Query/execution engine and line-mode fallback remain unchanged.

**Tech Stack:** Rust 2021/MSRV 1.85, existing `ratatui 0.29`/`crossterm 0.28.1` re-export, existing `polyorch-core::fs::FsRoot`, `unicode-width 0.2`; no new crate.

**Spec:** [`./DESIGN.md`](./DESIGN.md) (14 adjudications + round-2 review disposition, exact interfaces/keymap/footer/modal/security contract).

> **Status: adjudicated and round-2 panel revised, 2026-12-23; implementation not
> authorized yet.** Wait for explicit user approval. If any ruling changes, update
> DESIGN/PLAN before coding.

> **D93 addendum (2026-12-24):** sections below that mention fallbacks hiding Files,
> zero-width Orca guards, or `target:<id>#<verb>` execution prose are historical
> D86/D88 records. Current behavior adds full-body Files to fallback with a footer
> Files/Back toggle, uses a one-cell U+2800 blank guard on Files labels and
> Preview/Edit titles under all six Orca markers, and uses `target:<id>` with verb
> `<verb>` prose per the D93 hardening plan.

> **D88 addendum (2026-12-24):** panel-level controls were revised after implementation:
> per-pane collapse stubs (`PanelState.collapsed`), 1-col W/F sidebar rail, separate
> temporary `zoomed` state, `z` zoom + `h` fold keys, clickable title buttons, and
> removal of `Ctrl-B/Ctrl-J/+/_`; tests/evidence include the B-model coverage. The
> original 6a text below is historical context.

## Global Constraints

- Branch `next`; no push/public release/remote CI claim; commits `git commit -s`, C9
  shape <=72 chars, body <=72 chars; artifacts English (C4).
- TUI remains a thin frontend over `query_data`/CLI engine; launches only current
  `polyorch`; no arbitrary shell/external `$EDITOR`; no duplicate scheduler/credentials/
  redaction.
- All workspace reads/writes go through Task 0 strict FsRoot primitives; no `std::fs`
  writes in TUI; no new crate.
- Default state: `edit_enabled=false`, `edit_lock` from dry-run/frozen, `show_all=false`,
  `edit=None`, four panes visible, no maximize. `--dry-run` full-screen is gated to line
  mode by existing D80 rules (App-unit tests cover the lock); `--frozen` is locked in
  full-screen; default/`--locked` allow edits only after explicit gate. Layout/edit
  state is memory-only; no config/lock/local-state schema changes.
- Scope: edit existing/new UTF-8 files <=262144 bytes; new draft only until exclusive
  first save; new folder; rename; confirmed delete; basic undo/redo; Show all; collapse/
  maximize. Excluded: copy/move/paste, trash/delete undo, tabs/splits, syntax highlight/
  format/search-replace, external editor, digit pane jumps, drag resize/persist layout.
- Caps/rules: `FILE_PREVIEW_LIMIT_BYTES=EDIT_LIMIT_BYTES=262144`, `FILE_ENTRY_LIMIT=2000`,
  `NEW_FILE_MODE=0o644`, `UNDO_STEP_LIMIT=64`, `UNDO_BYTE_LIMIT=1048576`; protected
  dirs `.git/.polyorch/.pixi` view-only even Show all+edit, enforced on target/ancestors/
  recursive descendants; Show all shows all leading-dot entries; symlinks/invalid UTF-8
  names inert; preview/edit contents memory-only, sanitized before rendering.
- Layout: Ide iff `w>=100 && body_h>=18`; `sidebar_w=clamp(floor(w*30/100),28,48)`,
  `workspace_h=floor(body_h*55/100)`, `main_h=floor(body_h*60/100)`; fallbacks hide
  Files. Region-preserving maximize (right Main/Logs or left Workspace/Files); `+`/`_`
  toggle; `Ctrl-B` sidebar; `Ctrl-J` logs; layout keys Ide-only (status reason in
  fallback); PanelState remembers `last_sidebar_focus`; showing same-region sibling of
  maximized pane clears maximize first.
- Keymap: no digit pane jumps; `Ctrl-E` toggles edit gate; complete tables in DESIGN;
  execution keys `b/t/p/r/c` only via `execution_context` (Workspace focus or Main
  Details; existing selection/verb rules/reasons); no edit.* palette entries; repeat
  policy exact (Normal nav repeat allowed, command/state keys ignored; all Prompt/Confirm/
  Unsaved ignore repeat; Edit repeat for text/navigation only).
- Test commands: `polyorch-cli` is bin-only; unit tests
  `cargo test --locked -p polyorch-cli --bin polyorch <filter> -- --test-threads=1`;
  integration `--test tui_exec` / `--test tui_view`; core `-p polyorch-core --lib`.
  Never use `--lib` for `polyorch-cli`.
- `--plain`, non-TTY, disabled, `--no-mouse`, `--no-color` parity preserved; no new
  `#[ignore]`; no dependency manifest/lock changes.

## Review Focus

1. **Write safety:** default/edit-off/dry-run/frozen/protected dirs refuse every
   keyboard/mouse/footer/palette write; protected target/ancestor/descendant checks
   (nested `.git`, tutorial `.polyorch/.pixi`); strict paths incl relative in-root
   symlink parents and leaf symlinks; bounded prefix reads reject FIFO/Other; exclusive
   create/rename no-replace; exact `0o777` mode (0444/0755, special bits stripped); save
   conflict/pre-write read + documented concurrent-writer window; forced fallback paths.
2. **Text fidelity:** split/join line model preserves LF/CRLF, trailing empty lines,
   final newline and empty files; open->save unchanged byte-identical; new draft discard
   leaves no file; exclusive first save then state transition/second save; invalid UTF-8
   preview-only; mixed EOL/binary/oversized reject edit; non-UTF-8 names escaped/inert;
   cursor sanitized display-cell mapping and wrap/auto-scroll.
3. **State coherence:** unsaved guard covers q/Ctrl-C/Esc/selection/refresh/rename/delete
   (ancestor)/execution/palette/mouse/footer/toggle-off; guard save conflict retains
   buffer; delete-confirm vs unsaved ordering; rename updates rel/parent/MainView; layout
   visibility/maximize/same-region sibling/focus restoration/fallback Tab no trap;
   tiny terminal modal row fallback.
4. **Interaction parity:** complete key tables and modal precedence (Confirm > Prompt >
   Edit > Help/Palette/Filter > Normal); repeat rules; execution context selection/verb
   reasons shared by keys/palette/footer; Edit mouse ownership/Confirm buttons/prompt
   click; hidden/zero rects ignored; footer/status exact tokens/order/truncation;
   `--no-mouse` keyboard complete; wrapper/help truth.
5. **Regression/evidence:** existing Workspace details/filter/execution/cancel/log
   behavior, `--no-mouse`/`--no-color`, tiny/1x1 safety, migration of old tests (Focus/
   Wide/Ctrl-Z/action counts/Events titles/wrapper), exact negative-proof commands and
   no-new-dependency/no-new-ignore checks.

## File Structure

- Modify `crates/polyorch-core/src/fs.rs`: Task 0 strict/bounded/exclusive/exact-mode/
  no-replace primitives + injectable fallback tests.
- Create `crates/polyorch-cli/src/tui_layout.rs`, `tui_files.rs`, `tui_edit.rs`.
- Modify `crates/polyorch-cli/src/main.rs`, `crates/polyorch-cli/src/tui_fullscreen.rs`
  (including inline tests and `help_content()`), `polyorch.sh`, `scripts/check-entry.sh`.
- Modify `crates/polyorch-cli/tests/tui_exec.rs`,
  `crates/polyorch-cli/tests/tui_view.rs`.
- Modify `docs/derived/cli.md`, `docs/tutorials.md`, `docs/derived/outline.md`,
  `docs/plans/README.md`; create `docs/governance/tui-ide-layout-evidence.md`.
- No changes to adapters/providers/config/lock schemas/line mode.

---

### Task 0: Strict, bounded, exclusive, exact-mode FsRoot primitives (P2)

**Files:**
- Modify: `crates/polyorch-core/src/fs.rs` (append strict APIs/types/tests)
- Test: unit tests in `crates/polyorch-core/src/fs.rs` (`-p polyorch-core --lib`)

**Interfaces (exact, see DESIGN):**
- `StrictDirEntry { name: String /* verbatim UTF-8 or \\xNN escaped bytes */,
  name_is_utf8: bool, kind: FileKind, mode: u32, size: u64 }`,
  `StrictDirListing { entries, truncated }`,
  `BoundedBytes { bytes, truncated }`.
- `FsRoot::read_dir_strict(rel, limit)`, `read_file_bounded(rel, limit)`,
  `stat_strict(rel)`, `create_file_exclusive(rel, data, mode)`,
  `write_file_exact_mode(rel, data, mode)` (no replace flag),
  `rename_noreplace(from, to)`, `mkdir_strict(rel)`, `remove_strict(rel)`,
  `remove_dir_all_strict(rel)`.
- Strict resolution: `openat2 RESOLVE_BENEATH|RESOLVE_NO_MAGICLINKS|RESOLVE_NO_SYMLINKS`;
  fallback per-component `O_NOFOLLOW|O_DIRECTORY` + leaf `O_NOFOLLOW`, with test-only
  resolver/rename fallback injection.

- [x] **Step 1: Write failing core tests**

Add `strict_paths_reject_intermediate_relative_and_absolute_and_leaf_symlinks`,
`read_file_bounded_returns_prefix_truncated_and_rejects_fifo_other_and_growth`,
`read_dir_strict_stops_at_limit_and_escapes_non_utf8_names_without_collision`,
`create_file_exclusive_refuses_existing_atomically`,
`write_file_exact_mode_preserves_0444_0600_0755_and_strips_special_bits`,
`rename_noreplace_refuses_existing_files_and_dirs_without_replace_fallback`,
`mkdir_remove_strict_reject_escape_symlink_ancestors_and_force_fallback`.
Assert relative in-root symlink parent and leaf symlink rejected; limit+1 bytes returns
first limit bytes + truncated; FIFO/Other/dir rejected without blocking; 2001 entries ->
2000+truncated; two distinct invalid byte names produce distinct escaped strings;
exclusive existing fails bytes unchanged; 0444 stays 0444, 0755 stays 0755, setuid
stripped; rename existing fails both primary and forced fallback (dirs fallback returns
unsupported error); strict fallback path tested via injected mode.

Run: `cargo test --locked -p polyorch-core --lib fs::tests:: -- --test-threads=1`
Expected: compile/test failure.

- [x] **Step 2: Implement strict primitives in `fs.rs`; keep old APIs compatible**

Use strict resolver, `O_NONBLOCK`, regular-file fstat check, bounded loops, raw name
escaping, exclusive create, exact mode fchmod `& 0o777`, renameat2/link+unlink fallback,
strict mkdir/remove/remove_dir_all; add test-only fallback injection helpers.

Run: `cargo test --locked -p polyorch-core --lib fs::tests:: -- --test-threads=1`
Expected: PASS.

- [x] **Step 3: Commit**

`git add crates/polyorch-core/src/fs.rs && git commit -s -m "feat(fs): add strict bounded workspace primitives"`

---

### Task 1: Layout geometry + PanelState visibility/maximize/focus (P5, 6/6a)

**Files:**
- Create: `crates/polyorch-cli/src/tui_layout.rs`
- Modify: `crates/polyorch-cli/src/main.rs`, `crates/polyorch-cli/src/tui_fullscreen.rs`
  (migrate Focus/LayoutAreas references and **inline tests required to compile/pass**)
- Test: unit tests in `tui_layout.rs` (`--bin polyorch`)

**Interfaces:**
- `PaneId { Workspace, Files, Main, Logs }`, `LayoutMode { Ide, Compact, Stacked, Single }`,
  `PanelState { sidebar_visible, logs_visible, maximized: Option<PaneId>,
  last_sidebar_focus: PaneId }` default true/true/None/Workspace,
  `LayoutAreas { header, body, footer_status, footer_hints, panes: [Rect;4],
  inner: [Rect;4], mode }` + `pane(id)`/`inner_pane(id)`,
  `layout_areas(area, focus, state)`, `normalize_focus(focus, mode, state)`,
  `PaneId::is_visible(mode, state)`, `cycle_visible(mode, state, forward)`.

- [x] **Step 1: Write failing geometry/state tests**

Add `ide_layout_geometry_at_100x30`, `ide_layout_boundary_requires_100x23_or_higher`,
`ide_layout_hides_files_in_compact_stacked_single`,
`ide_single_compact_stacked_tab_cycle_does_not_trap`,
`ide_sidebar_toggle_expands_main_and_logs`, `ide_logs_toggle_expands_main`,
`ide_both_hidden_main_fills_body`,
`ide_maximize_right_region_keeps_sidebar_and_left_region_keeps_right`,
`ide_maximize_toggle_restore_preserved_flags_and_hide_maximized_fallback`,
`ide_show_same_region_sibling_while_maximized_clears_maximize_and_focuses_it`,
`ide_other_region_show_preserves_maximize_and_reopen_focus`,
`ide_fallback_retains_state_and_focus_normalizes_on_return`. Assert normal 100x30 rects:
Workspace `(0,3,30,13)`, Files `(0,16,30,12)`, Main `(30,3,70,15)`, Logs `(30,18,70,10)`;
region-preserving maximize; sibling-show rule; `_` clears maximize only; fallback retains
state; 1x1/0x0 safe.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_layout -- --test-threads=1`
Expected: failure.

- [x] **Step 2: Implement layout module and migrate `Focus` to `PaneId`**

Exact formulas/rules; update inline `tui_fullscreen.rs` compile references and old
inline layout/focus tests in this task (old `Focus::Targets/Details`, `LayoutMode::Wide`,
geometry/action count assertions) so `--bin polyorch` tests compile/pass; integration
coordinate tests migrate in Task 6.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_layout -- --test-threads=1`
Expected: PASS.

- [x] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_layout.rs crates/polyorch-cli/src/main.rs crates/polyorch-cli/src/tui_fullscreen.rs && git commit -s -m "feat(tui): add IDE layout and panel state"`

---

### Task 2: Files model, preview, Show all, protected state dirs, file operations (P3/P4)

**Files:**
- Create: `crates/polyorch-cli/src/tui_files.rs`
- Modify: `crates/polyorch-cli/src/main.rs`
- Test: unit tests in `tui_files.rs` (`--bin polyorch`)

**Interfaces:**
- `FILE_PREVIEW_LIMIT_BYTES=262144`, `FILE_ENTRY_LIMIT=2000`;
  `is_protected_path(rel) -> bool` checks any component; FileTree target/ancestor/recursive
  descendant protection.
- `FileTree { root: FsRoot, expanded, show_all, rows, error }`:
  `open(root)`, `fs_root() -> &FsRoot`, `rows()`, `toggle(rel)`, `set_expanded(rel,bool)`,
  `refresh()`, `set_show_all(bool)`, `preview(rel) -> Result<FilePreview,String>`,
  `create_dir(dir,name) -> Result<String,String>`, `rename(rel,new_name) ->
  Result<String,String>`, `delete(rel) -> Result<(),String>`. **No `create_file`.**
- `FileRow { rel,label,kind: FileRowKind,depth,expanded }`,
  `FileRowKind::{Dir,File,Symlink,Other,Truncated,Error}`,
  `FilePreview { rel,bytes,lines,binary,truncated,invalid_utf8 }`.

- [x] **Step 1: Write failing files tests**

Add `file_tree_sorts_dirs_before_files_and_skips_all_dot_entries_by_default`,
`file_tree_show_all_includes_state_dirs_dotfiles_but_protected_mutations_refused`,
`file_tree_protects_nested_and_ancestor_directories_containing_git_polyorch_pixi`,
`file_tree_never_follows_symlinks_or_relative_symlink_parents`,
`file_tree_lists_non_utf8_names_as_distinct_inert_error_rows`,
`file_tree_lists_other_kind_inert`, `file_tree_caps_directory_entries`,
`file_tree_refresh_preserves_existing_expansion`,
`file_preview_prefix_truncated_binary_invalid_utf8_and_escape_paths`,
`file_create_dir_validates_single_component_and_refuses_existing_and_symlink_parent`,
`file_rename_noreplace_refuses_existing_protected_ancestor_and_descendant`,
`file_delete_refuses_protected_ancestor_or_descendant_and_handles_file_recursive_dir`.
Assert `.env`/dotfiles hidden when show_all=false; show_all shows all; protected dirs
read-only; nested `.git`/`.polyorch` descendant or ancestor delete/rename refused; two
distinct invalid byte names distinct/inert; Other inert; preview uses prefix truncated;
binary/invalid UTF-8 markers; names validated; rename/delete protections.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_files -- --test-threads=1`
Expected: failure.

- [x] **Step 2: Implement `tui_files.rs`**

Use only Task 0 strict primitives; implement protected component check and recursive
descendant scan for delete/rename dirs; show_all all dotfiles; escaped names; no file
creation; mutations update rows/expansion; preview memory-only; errors sanitized later.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_files -- --test-threads=1`
Expected: PASS.

- [x] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_files.rs crates/polyorch-cli/src/main.rs && git commit -s -m "feat(tui): add files tree, preview, and operations"`

---

### Task 3: Bounded edit session: drafts, split/join EOL/UTF-8 fidelity, mode, undo, conflict save (P3)

**Files:**
- Create: `crates/polyorch-cli/src/tui_edit.rs`
- Modify: `crates/polyorch-cli/src/main.rs`
- Test: unit tests in `tui_edit.rs` (`--bin polyorch`)

**Interfaces:**
- `EDIT_LIMIT_BYTES=262144`, `NEW_FILE_MODE=0o644`, `UNDO_STEP_LIMIT=64`,
  `UNDO_BYTE_LIMIT=1048576`, `LineEnding::{Lf,CrLf}`.
- `EditSession { rel: Option<String>, parent: Option<String>, name: Option<String>,
  new_file: bool, mode: u32, original_bytes, line_ending, lines, cursor_row, cursor_col,
  dirty, undo, redo }` with `open(root, rel)`, `new_file(parent, name)`, edit/nav
  methods, `undo/redo`, `text`, `save(root)`, `is_dirty`, `rename_target(new_rel)`.
- Lines are exact split preserving trailing empty elements; serialization `join(eol)`.

- [x] **Step 1: Write failing edit tests**

Add `edit_open_rejects_protected_binary_oversized_invalid_utf8_mixed_eol_and_fifo`,
`edit_new_draft_discard_creates_no_file`,
`edit_new_draft_first_save_exclusive_then_second_save_replaces`,
`edit_open_save_preserves_bytes_lf_crlf_empty_and_trailing_empty_lines`,
`edit_enter_and_backspace_toggle_final_newline_and_preserve_crlf`,
`edit_insert_delete_cursor_char_columns_and_overflow_wrap`,
`edit_undo_redo_bounds_and_byte_cap_policy`,
`edit_save_captures_and_preserves_0444_0600_0755_plain_mode_bits`,
`edit_new_file_default_0644_mode`,
`edit_save_rejects_external_change_deleted_and_truncated_file`,
`edit_rename_target_updates_rel_and_protected_check`,
`edit_rejects_escape_paths`. Assert first save clears new_file/sets rel; second save
replaces existing; split/join exact bytes; final newline add/remove; suffix newline;
undo drop-oldest cap; modes; new mode 0644; conflict keeps dirty/disk unchanged; rename
protected refused.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_edit -- --test-threads=1`
Expected: failure.

- [x] **Step 2: Implement `tui_edit.rs`**

Implement split/join line model, strict UTF-8/EOL detection, mode capture, protected
path check on open/new/save/rename_target, `read_file_bounded` conflict compare,
exclusive first save with state transition, exact-mode replace, undo snapshots/caps,
rename_target.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_edit -- --test-threads=1`
Expected: PASS.

- [x] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_edit.rs crates/polyorch-cli/src/main.rs && git commit -s -m "feat(tui): add bounded edit session"`

---

### Task 4: App state, gates, rendering, modals/guards, root helper, cache (P1/P4/P5)

**Files:**
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs`,
  `crates/polyorch-cli/src/main.rs` (add `workspace_root(flags)` helper)
- Test: unit tests in `tui_fullscreen.rs` (`--bin polyorch`)

**Interfaces:**
- App fields: `edit_enabled: bool`, `edit_lock: Option<&'static str>`, `show_all`,
  `panel: PanelState`, `files`, `files_error`, `files_selection`, `files_scroll`,
  `files_filter_query/active`, `preview_cache: Option<(String,
  Result<FilePreview,String>)>`, `main_view: MainView`, `main_scroll`, `main_wrap`,
  `edit: Option<EditSession>`, `last_navigator`, modals from DESIGN.
- `can_edit(&App) -> Result<(), &'static str>` single enablement source; `FilePrompt`,
  `ConfirmKind` (Delete/Unsaved/Clean), `PendingAction` enums;
  `resolve_unsaved(pending)`; render pipeline sanitize-first/display-width wrap/cursor
  cell mapping; `workspace_root(flags)` reused by `build_file_tree`.

- [x] **Step 1: Write failing render/state/guard tests**

Add `ide_render_four_panes_titles_and_state_indicators_100x30`,
`ide_workspace_details_and_file_preview_switch_main`,
`ide_edit_gate_default_off_refuses_all_write_paths_and_palette_mouse_footer`,
`ide_edit_gate_ctrl_e_and_dry_run_frozen_locks`,
`ide_show_all_dotfiles_preview_only_protected_dirs_read_only`,
`ide_new_file_draft_discard_no_file_and_first_save_transition`,
`ide_edit_cursor_wrap_auto_scroll_after_sanitized_cjk_emoji_combining_tab_bidi_controls`,
`ide_preview_edit_content_privacy_canary_not_in_logs_status_events_provenance`,
`sanitize_preview_edit_and_filename_render_controls`,
`ide_unsaved_guard_covers_q_ctrl_c_esc_selection_refresh_ancestor_rename_delete_run_palette_mouse_footer_gate_toggle`,
`ide_guard_save_conflict_retains_buffer_and_modal`,
`ide_delete_confirm_before_unsaved_order_and_discard_then_rename_delete`,
`ide_rename_edited_file_and_ancestor_updates_rel_parent_mainview`,
`ide_refresh_preserves_expansion_selection_cache_and_unchanged_edit`,
`ide_preview_cache_avoids_reread_and_invalidates_on_selection_showall_edit_refresh`,
`ide_workspace_root_matches_relative_positional_and_symlinked_manifest`,
`ide_collapse_maximize_rects_focus_restore_and_sibling_rule`,
`ide_tiny_modal_fallback_rows_40x10_20x4_10x3_1x1_and_repeat_ignored`,
`ide_delete_confirm_recursive_cancel_and_protected_ancestor_refused`. Assert gates and
reasons via keyboard/palette/mouse/footer, dry-run/frozen lock, protected dirs, draft no
file, privacy canary absent from logs/status/events/provenance, sanitizer on preview/
edit/filenames, cursor mapping, guard paths/order/conflict, canonical root, cache,
tiny fallback, repeat ignore.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
Expected: failures.

- [x] **Step 2: Implement state/render/modals/root/cache/guards**

Extract `workspace_root(flags)` from `load_config` in `main.rs`; compute `edit_lock`
from flags; single `can_edit` gate; render exact panes/state/tiny fallback; sanitize
first and compute cursor/display width; preview cache invalidation; modal/confirm/guard
state machine with Counter ordering Delete/Unsaved; rename/delete/ancestor edit path
updates; privacy (no contents in logs/status/provenance).

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
Expected: PASS.

- [x] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/src/main.rs && git commit -s -m "feat(tui): add IDE state, gates, guards, and modals"`

---

### Task 5: Final keymap, execution context, mouse/filter/footer/palette/help parity (P1/P5/P6)

**Files:**
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (dispatch, `ACTIONS`,
  `help_content()`, footer/status/render hits)
- Test: unit tests in `tui_fullscreen.rs` (`--bin polyorch`)

**Interfaces:**
- `execution_context(&App) -> Result<Selection, &'static str>` enforcing focus/Workspace/
  Main-Details plus existing selection/verb rules; registry actions excluding
  `edit.save/undo/redo` (Edit palette blocked); deterministic status/footer tables and
  disabled reason strings from DESIGN; complete keymap/repeat/mouse matrix.

- [x] **Step 1: Write failing interaction tests**

Add `ide_complete_normal_workspace_files_main_logs_edit_keymaps`,
`ide_ctrl_e_z_h_collapse_zoom_and_fallback_layout_status`,
`files_keys_expand_open_new_folder_rename_delete_showall_edit_semantics`,
`main_escape_precedence_and_edit_enter`,
`edit_mode_owns_text_blocks_help_palette_filter_layout_execution_and_control_keys`,
`edit_ctrl_s_ctrl_z_ctrl_y_escape_and_normal_ctrl_z_help_palette_filter_suspend`,
`repeat_normal_commands_ignored_nav_repeat_allowed_modals_ignore_repeat_edit_text_repeat`,
`execution_context_focus_and_selection_verb_reasons_shared_by_keys_palette_footer`,
`ide_mouse_edit_swallow_confirm_prompt_buttons_swallow_hidden_rect_wheel_scrollbar_cancel`,
`footer_status_tokens_100x30_60x18_40x10_compact_and_palette_order_disabled_reasons`,
`help_content_and_no_mouse_parity`. Assert complete key tables (no `as earlier`),
Ide-only toggles, Edit keys ignore controls, repeat policy incl palette Clean, execution
disabled reasons including task only r/config/section/reference, mouse ownership/confirm
buttons/prompt click, footer exact tokens/status suffix, help content keys, no new
palette edit actions, `--no-mouse` complete.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
Expected: failure.

- [x] **Step 2: Implement dispatch/context/actions/help/mouse/footer**

Implement exact keymap/repeat/modal precedence/execution_context; update ACTIONS/help/
footer tables/palette order/reasons; Edit mouse swallow + wheel Main scroll; Confirm
buttons/Prompt click; handle same-region sibling maximize; status suffix exact; scroll
drag cancellation matrix; update `help_content()` to new keys (wrapper/check-entry in
Task 6).

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
Expected: PASS.

- [x] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_fullscreen.rs && git commit -s -m "feat(tui): add complete IDE keymap and parity"`

---

### Task 6: PTY migration, wrapper/docs/help truth, negative proofs, full gates

**Files:**
- Modify: `crates/polyorch-cli/tests/tui_exec.rs`,
  `crates/polyorch-cli/tests/tui_view.rs`, `polyorch.sh`, `scripts/check-entry.sh`,
  `docs/derived/cli.md`, `docs/tutorials.md`, `docs/derived/outline.md`,
  `docs/plans/README.md`
- Create: `docs/governance/tui-ide-layout-evidence.md`
- Test: PTY, `tui_view`, wrapper entry check, core/CLI/workspace suites

**Interfaces:**
- Consumes Tasks 0-5; PTY helpers become resize-aware (`PtySession::screen` uses current
  winsize rows/cols), local focus-aware `ide_rect(w,h,focus,state)`, positive wait
  before negative assertions.
- Produces migrated integration/inline tests, updated static/in-app help, evidence with
  exact commands/proofs.

- [x] **Step 1: Migrate old tests and add failing PTY/doc/wrapper tests**

Add PTY `tty_fullscreen_ide_layout_navigation_preview_mouse_and_toggles`,
`tty_fullscreen_edit_save_new_rename_delete_and_unsaved_guard`,
`tty_fullscreen_frozen_edit_lock_and_no_mouse_tiny_modal_fallback`,
`tty_fullscreen_resize_ide_compact_back_focus_and_single_tab_cycle`,
`tty_fullscreen_relative_and_symlinked_manifest_root`. Migrate existing assertions:
inline `tui_fullscreen.rs` old Focus/Wide/Ctrl-Z all-modes/help/action-count tests
(completed in Tasks 1/5 as needed); `tui_exec.rs` old 100x30 coordinates, `Events` title,
action-count `16/16` assertions, Tab-to-Details flows, wrapper static help; `tui_view.rs`
doc markers. Update `polyorch.sh`/`scripts/check-entry.sh` expected help to include
Workspace/Files/Main/Logs, edit gate/Ctrl-E, Show all, Ctrl-B/Ctrl-J/+_, Notes
dry-run/frozen, no digit claims, no copy/move/external-editor claims.

Run:
`cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1`
`cargo test --locked -p polyorch-cli --test tui_view -- --test-threads=1`
`bash scripts/check-entry.sh`
Expected: red until docs/help/wrapper/tests aligned.

- [x] **Step 2: Update docs/help and record proof matrix with exact commands**

Update `docs/derived/cli.md` TUI contract (layout/gates/protected dirs/dry-run/frozen/
credential wording both occurrences: no task/provider/plugin credentials; selected
local files memory-only/not recorded; new draft/EOL/UTF-8/save conflict), `docs/
tutorials.md`, `docs/derived/outline.md`, plan index; create
`docs/governance/tui-ide-layout-evidence.md` with exact commands and plant -> observe
red -> `git checkout -- <file>` -> green procedure for each proof row:

| Rule | Test / command |
|---|---|
| strict paths/fallback | `cargo test --locked -p polyorch-core --lib fs::tests::strict_paths_reject_intermediate_relative_and_absolute_and_leaf_symlinks -- --exact` |
| bounded prefix/FIFO/truncated | `cargo test --locked -p polyorch-core --lib fs::tests::read_file_bounded_returns_prefix_truncated_and_rejects_fifo_other_and_growth -- --exact` |
| escaped non-UTF8 dir names | `... fs::tests::read_dir_strict_stops_at_limit_and_escapes_non_utf8_names_without_collision -- --exact` |
| exclusive create/no-replace/mode | core tests `create_file_exclusive_*`, `write_file_exact_mode_*`, `rename_noreplace_*` |
| protected ancestor/nested dirs | `cargo test --locked -p polyorch-cli --bin polyorch tui_files -- --test-threads=1`; `ide_delete_confirm_recursive_cancel_and_protected_ancestor_refused` |
| new draft/EOL/UTF8/mode/second save | `cargo test --locked -p polyorch-cli --bin polyorch tui_edit -- --test-threads=1` |
| edit gates & mode locks | `... --bin polyorch ide_edit_gate_ -- --test-threads=1` |
| privacy canary/sanitizer/cursor | `... --bin polyorch ide_preview_edit_content_privacy_canary_not_in_logs_status_events_provenance`, `sanitize_preview_edit_and_filename_render_controls`, `ide_edit_cursor_wrap_auto_scroll_after_sanitized_cjk_emoji_combining_tab_bidi_controls` |
| guard paths/order/conflict/rename | `... --bin polyorch ide_unsaved_guard_`, `ide_guard_save_conflict_`, `ide_delete_confirm_before_unsaved_order_`, `ide_rename_edited_file_` |
| root helper | `... --bin polyorch ide_workspace_root_matches_relative_positional_and_symlinked_manifest` |
| layout/maximize/sibling/focus | `... --bin polyorch tui_layout -- --test-threads=1`; `ide_collapse_maximize_` |
| tiny modal/repeat/mouse/modal | `... --bin polyorch ide_tiny_modal_fallback_rows_`, `repeat_normal_commands_ignored_`, `ide_mouse_edit_swallow_` |
| keymap/execution/footer/help | `... --bin polyorch ide_complete_normal_workspace_files_main_logs_edit_keymaps`, `execution_context_focus_`, `footer_status_tokens_`, `help_content_and_no_mouse_parity` |
| PTY/wrapper/docs | `--test tui_exec`, `--test tui_view`, `bash scripts/check-entry.sh` |
| no new dependency | `git diff --quiet 4371be2..HEAD -- Cargo.toml Cargo.lock` (expect 0) |
| no new `#[ignore]` | `git diff 4371be2..HEAD -- '*.rs' \| grep '^+' \| grep -q '#\\[ignore\\]' && exit 1 \|\| echo ok` (expect ok) |

Each proof: plant mutation (e.g. disable strict no-symlink, remove edit gate, omit
protected descendant scan, alter status/footer token), run exact test/command, expect
non-zero; `git checkout -- <planted file>`, rerun expect 0; log exact command/output in
evidence.

- [x] **Step 3: Full gates and commit**

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
bash scripts/check.sh --strict
bash scripts/ci/run-lane.sh fast
bash scripts/ci/run-lane.sh msrv
bash scripts/ci/run-lane.sh integration
bash scripts/ci/run-lane.sh security
bash scripts/ci/run-lane.sh system
bash scripts/ci/run-lane.sh perf
```

Expected: all PASS; `status.md < 8000 B`; `AGENTS.md <= 16384 B`; evidence updated.

Commit:
`git add crates/polyorch-cli/tests/tui_exec.rs crates/polyorch-cli/tests/tui_view.rs polyorch.sh scripts/check-entry.sh docs/derived/cli.md docs/tutorials.md docs/derived/outline.md docs/plans/README.md docs/governance/tui-ide-layout-evidence.md && git commit -s -m "test(tui): cover IDE layout, files, and editing"`

## Acceptance Matrix

| ID | Requirement | Evidence | Task |
| :--- | :--- | :--- | :--- |
| I0 | Strict/bounded/exclusive/exact-mode/no-replace FsRoot incl fallbacks | Task 0 core tests | 0 |
| I1 | Geometry, PanelState collapse/maximize/same-region sibling/focus, fallback Tab | Task 1 tests | 1 |
| I2 | Files tree/preview/Show all/protected ancestor+descendant/file ops | Task 2 tests | 2 |
| I3 | Draft-only new, split/join EOL/UTF-8, mode capture/0644, undo caps, conflict save | Task 3 tests | 3 |
| I4 | App gates/mode lock, render, modals/guards/root/cache/cursor/privacy/sanitize/tiny | Task 4 tests | 4 |
| I5 | Complete keymaps, repeat, execution context, mouse/footer/palette/help parity | Task 5 tests | 5 |
| I6 | PTY/wrapper/docs migration, proof matrix, no-deps/no-ignore checks, full gates | Task 6 tests/evidence/gates | 6 |

## Self-Review

- **Spec coverage:** all layout 1-6a + P1-P6 + round-2 disposition items map to Tasks 0-6;
  every High/Medium review fix has an interface/test/proof row; deferred items excluded.
- **Step scan:** steps name exact test/command/file/interface/commit; bin-only commands
  use `--bin polyorch`; core uses `--lib`; integration uses `--test`.
- **Type consistency:** FsRoot APIs, `PanelState`, `FileTree` (no create_file),
  `EditSession` (mode, split/join lines, first-save transition), `App` (`edit_lock`,
  `can_edit`, `workspace_root`, preview cache), modal enums, keymap/footer/actions match
  DESIGN.
- **Review Focus:** five failure classes each have named tests/proofs across Tasks 0-6.
- **Proportion:** plan carries decisions/interfaces/tests, not implementation bodies.
