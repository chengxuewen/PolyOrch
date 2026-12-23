# TUI IDE Layout Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use parallel-subagent-delivery (recommended, for multi-task dispatch) or executing-plans (inline) to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the three-column TUI with an adjudicated IDE workbench: Workspace over Files, context-driven Main (Details / file preview / edit), bottom Logs, explicit Show all and Edit gates, protected state dirs, region-preserving collapse/maximize, and complete file operations with bounded editing.

**Architecture:** Add strict append-only FsRoot primitives first, then one pure layout module (`tui_layout.rs`), one FsRoot-backed files model (`tui_files.rs`), one bounded edit session (`tui_edit.rs`), and `tui_fullscreen.rs` state/render/input/modals. Query/execution engine and line-mode fallback stay unchanged.

**Tech Stack:** Rust 2021/MSRV 1.85, existing `ratatui 0.29`/`crossterm 0.28.1` re-export, existing `polyorch-core::fs::FsRoot`, `unicode-width 0.2`; no new crate.

**Spec:** [`./DESIGN.md`](./DESIGN.md) (14 adjudications, architecture, core interfaces, keymap, modal/security contract).

> **Status: adjudicated, 2026-12-23; implementation not authorized yet.** Wait for explicit
> user approval to execute. If any ruling changes, update DESIGN/PLAN before coding.

## Global Constraints

- Branch `next`; no push/public release/remote CI claim; commits `git commit -s`, C9
  shape <=72 chars, body <=72 chars; artifacts English (C4).
- TUI remains a thin frontend over `query_data`/CLI engine; launches only current
  `polyorch`; no arbitrary shell/external `$EDITOR`; no duplicate scheduler/credentials/
  redaction.
- All workspace reads/writes go through `FsRoot` strict primitives (Task 0); no
  `std::fs` writes in TUI; no new crate.
- Default state: `edit_enabled=false`, `show_all=false`, no edit session, four panes
  visible, no maximize. `--dry-run`/`--frozen` force `edit_enabled=false`; default/
  `--locked` allow edits only after explicit gate. Layout/edit state memory-only; no
  config/lock/local-state schema changes.
- Scope: edit existing/new UTF-8 text files <=262144 bytes; new file draft only until
  first save; new folder; rename; confirmed delete; basic undo/redo; Show all; collapse/
  maximize. Excluded: copy/move/paste, trash/delete undo, tabs/splits, syntax highlight/
  format/search-replace, external editor, digit pane jumps, drag resize/persist layout.
- Caps/rules: `FILE_PREVIEW_LIMIT_BYTES=EDIT_LIMIT_BYTES=262144`, `FILE_ENTRY_LIMIT=2000`,
  `UNDO_STEP_LIMIT=64`, `UNDO_BYTE_LIMIT=1048576`; protected state dirs `.git`,
  `.polyorch`, `.pixi` view-only even Show all+edit; symlinks always inert; invalid
  UTF-8 names inert; preview/edit contents memory-only (not logs/events/provenance).
- Layout: Ide iff `w>=100 && body_h>=18`; `sidebar_w=clamp(floor(w*30/100),28,48)`,
  `workspace_h=floor(body_h*55/100)`, `main_h=floor(body_h*60/100)`; fallbacks hide
  Files. Region-preserving maximize: right Main/Logs or left Workspace/Files; `+`/`_`
  toggle; `Ctrl-B` sidebar; `Ctrl-J` logs; `PanelState` remembers `last_sidebar_focus`.
- Keymap: no digit pane jumps; `Ctrl-E` toggles edit gate; existing Normal keys preserved;
  execution keys `b/t/p/r/c` only via `execution_context` (focus Workspace or Main
  Details); `x`/Ctrl-C cancel running job globally; Edit mode owns text keys and
  `Ctrl-S`/`Ctrl-Z`/`Ctrl-Y`; Ctrl-C idle follows unsaved guard; external SIGTERM/SIGHUP
  cannot prompt and is documented as losing memory-only buffers.
- Test commands: `polyorch-cli` is bin-only (`[[bin]] name = "polyorch"`); unit tests use
  `cargo test --locked -p polyorch-cli --bin polyorch <filter> -- --test-threads=1`;
  integration tests `--test tui_exec` / `--test tui_view`; core `-p polyorch-core --lib`.
  Never use `--lib` for `polyorch-cli`.
- `--plain`, non-TTY, disabled, `--no-mouse`, `--no-color` parity preserved; no new
  `#[ignore]`.

## Review Focus

1. **Write safety:** default/edit-off/dry-run/frozen/protected dirs refuse every
   keyboard/mouse/footer/palette write; strict no-symlink paths incl relative in-root
   symlink parents; bounded read/dir caps; exclusive create/rename no-overwrite; exact
   permission bits (0444/0600/0755); save conflict and sequential/race boundaries.
2. **Text fidelity:** open->save unchanged byte-identical; LF/CRLF + final newline
   preservation; new draft discard leaves no file; invalid UTF-8 preview-only; mixed
   newlines/binary/oversized rejected; non-UTF-8 filenames inert; cursor char/display
   wrapping and scroll keep cursor visible.
3. **State coherence:** unsaved guard covers q/Ctrl-C/Esc/selection/refresh/rename/delete
   (including ancestor)/execution/palette/mouse/footer; guard save conflict retains
   buffer; rename updates edit rel/MainView; layout visibility/maximize restore focus and
   preserve state across fallback resize; fallback Single Tab does not trap.
4. **Interaction parity:** final keymap and modal precedence (Confirm > Prompt > Edit >
   Help/Palette/Filter > Normal); execution context disables verbs outside Workspace/
   Main-Details; mouse click/wheel/scrollbar hit zero-rect skipped; prompts/confirms
   swallow clicks and ignore repeat; footer/help/palette deterministic/clickable;
   `--no-mouse` keyboard complete.
5. **Regression/evidence:** existing Workspace details/filter/execution/cancel/log
   follow/wrap/scrollbar/PTY behavior, `--no-mouse`/`--no-color`, tiny/1x1 safety, docs/
   help truthfulness, and exact negative proofs/commands remain valid.

## File Structure

- Modify `crates/polyorch-core/src/fs.rs`: Task 0 strict/bounded/exclusive/exact-mode
  primitives + tests (only existing core file changed).
- Create `crates/polyorch-cli/src/tui_layout.rs`, `tui_files.rs`, `tui_edit.rs`.
- Modify `crates/polyorch-cli/src/main.rs`, `tui_fullscreen.rs`.
- Modify `crates/polyorch-cli/tests/tui_exec.rs`, `tests/tui_view.rs`.
- Modify `docs/derived/cli.md`, `docs/tutorials.md`, `docs/derived/outline.md`,
  `docs/plans/README.md`; create `docs/governance/tui-ide-layout-evidence.md`.
- No changes to adapters/providers/config/lock schemas/line mode.

---

### Task 0: Strict, bounded, exclusive, exact-mode FsRoot primitives (P2)

**Files:**
- Modify: `crates/polyorch-core/src/fs.rs` (append methods/types + tests)
- Test: unit tests in `crates/polyorch-core/src/fs.rs`

**Interfaces:**
- Produces (exact signatures from DESIGN):
  `StrictDirEntry`, `StrictDirListing`,
  `FsRoot::read_dir_strict(&self, rel: &str, limit: usize) -> Result<StrictDirListing>`,
  `read_file_limited(&self, rel: &str, limit: u64) -> Result<Vec<u8>>`,
  `stat_strict(&self, rel: &str) -> Result<StatInfo>`,
  `create_file_exclusive(&self, rel: &str, data: &[u8], mode: u32) -> Result<()>`,
  `write_file_exact_mode(&self, rel: &str, data: &[u8], mode: u32, replace: bool) ->
  Result<()>`, `rename_noreplace(&self, from: &str, to: &str) -> Result<()>`,
  `mkdir_strict(&self, rel: &str) -> Result<()>`, `remove_strict(&self, rel: &str) ->
  Result<()>`, `remove_dir_all_strict(&self, rel: &str) -> Result<()>`.
  Existing APIs/signatures unchanged.

- [ ] **Step 1: Write failing core tests**

Add `strict_paths_reject_intermediate_relative_and_absolute_symlinks`,
`read_file_limited_stops_at_limit_plus_one_and_rejects_growth`,
`read_dir_strict_stops_at_limit_and_marks_non_utf8_names`,
`create_file_exclusive_refuses_existing_atomically`,
`write_file_exact_mode_preserves_0444_0600_0755_and_strips_special_bits`,
`rename_noreplace_refuses_existing_without_fallback_replace`,
`mkdir_remove_strict_reject_escape_and_symlink_parents`. Assert a relative in-root
symlink parent rejected; read of limit+1 bytes errors/truncates per contract; huge/
sparse file not allocated; 2001 entries yields `truncated=true` with 2000 entries; non-
UTF-8 name `name_is_utf8=false`; exclusive create existing fails without changing bytes;
0444 stays 0444 (not 0644), 0755 stays 0755, setuid bit stripped; rename onto existing
fails and leaves target intact even in fallback path; mkdir existing fails; remove_strict
does not follow symlink.

Run: `cargo test --locked -p polyorch-core --lib fs::tests:: -- --test-threads=1`
Expected: compile/test failure (missing types/methods).

- [ ] **Step 2: Implement strict primitives in `fs.rs`**

Use openat2 `RESOLVE_BENEATH|RESOLVE_NO_MAGICLINKS|RESOLVE_NO_SYMLINKS` when available,
fallback per-component openat with `O_NOFOLLOW|O_DIRECTORY` and leaf `O_NOFOLLOW`; bounded
read loop with `Read::take(limit+1)` and size check; read_dir loop stop at limit+1 and
raw name bytes UTF-8 check; create `O_CREAT|O_EXCL|O_WRONLY|O_CLOEXEC`; exact mode via
`fchmod(mode & 0o777)`; rename no-replace via `renameat2` or link+unlink fallback; strict
mkdir/remove/remove_dir_all; keep old methods compatible.

Run: `cargo test --locked -p polyorch-core --lib fs::tests:: -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

`git add crates/polyorch-core/src/fs.rs && git commit -s -m "feat(fs): add strict bounded workspace primitives"`

---

### Task 1: Layout geometry plus PanelState visibility/maximize/focus semantics (P5, 6/6a)

**Files:**
- Create: `crates/polyorch-cli/src/tui_layout.rs`
- Modify: `crates/polyorch-cli/src/main.rs`, `crates/polyorch-cli/src/tui_fullscreen.rs`
- Test: unit tests in `tui_layout.rs` (`--bin polyorch`)

**Interfaces:**
- Consumes: `ratatui::layout::{Constraint, Direction, Layout, Rect}`.
- Produces:
  - `PaneId { Workspace, Files, Main, Logs }`, `LayoutMode { Ide, Compact, Stacked, Single }`.
  - `PanelState { sidebar_visible: bool, logs_visible: bool, maximized: Option<PaneId>,
    last_sidebar_focus: PaneId }` default `true,true,None,Workspace`.
  - `LayoutAreas { header, body, footer_status, footer_hints, panes: [Rect;4],
    inner: [Rect;4], mode }` with `pane(id)`, `inner_pane(id)`.
  - `layout_areas(area, focus, state) -> Option<LayoutAreas>`,
    `normalize_focus(focus, mode, state) -> PaneId`,
    `PaneId::is_visible(mode, state)`, `cycle_visible(mode, state, forward)`.

- [ ] **Step 1: Write failing geometry/state tests**

Add `ide_layout_geometry_at_100x30`, `ide_layout_boundary_requires_100x23_or_higher`,
`ide_layout_hides_files_in_compact_stacked_single`,
`ide_single_and_compact_tab_cycle_does_not_trap`,
`ide_sidebar_toggle_expands_main_and_logs`, `ide_logs_toggle_expands_main`,
`ide_both_hidden_main_fills_body`,
`ide_maximize_right_region_keeps_sidebar_and_left_region_keeps_right`,
`ide_maximize_toggle_restore_and_preserved_visibility`,
`ide_hide_maximized_pane_clears_maximize_and_falls_back`,
`ide_reopen_sidebar_restores_last_sidebar_focus`,
`ide_fallback_retains_state_for_resize`. Assert normal 100x30 rects:
Workspace `(0,3,30,13)`, Files `(0,16,30,12)`, Main `(30,3,70,15)`, Logs `(30,18,70,10)`;
maximized Logs hides Main but keeps sidebar 30 cols; maximized Workspace hides Files but
keeps right region; `_` clears maximize only and preserves hidden flags; fallback retains
state; 1x1/0x0 safe.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_layout -- --test-threads=1`
Expected: failure (missing module/types).

- [ ] **Step 2: Implement `tui_layout.rs` and migrate `Focus` to `PaneId`**

Exact formulas/state rules from DESIGN; header/footer D81 formulas; fallback modes keep
Workspace/Main/Logs and hide Files; Single/Compact/Stacked Tab cycle visible set without
trapping; normalize focus on add/remove hidden/maximize/resize; preserve state.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_layout -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_layout.rs crates/polyorch-cli/src/main.rs crates/polyorch-cli/src/tui_fullscreen.rs && git commit -s -m "feat(tui): add IDE layout and panel state"`

---

### Task 2: Files model, preview, Show all, protected state dirs, file operations (P3/P4)

**Files:**
- Create: `crates/polyorch-cli/src/tui_files.rs`
- Modify: `crates/polyorch-cli/src/main.rs`
- Test: unit tests in `tui_files.rs` (`--bin polyorch`)

**Interfaces:**
- Consumes: Task 0 strict `FsRoot` primitives.
- Produces:
  - Constants `FILE_PREVIEW_LIMIT_BYTES=262144`, `FILE_ENTRY_LIMIT=2000`.
  - `FileTree { root: FsRoot, expanded, show_all, rows, error }` with
    `open(root) -> Result<Self,String>`, `fs_root(&self) -> &FsRoot`, `rows()`,
    `toggle(rel)`, `set_expanded(rel, expanded)`, `refresh()`, `set_show_all(bool)`,
    `preview(rel) -> Result<FilePreview,String>`,
    `create_file(dir, name) -> Result<String,String>`,
    `create_dir(dir, name) -> Result<String,String>`,
    `rename(rel, new_name) -> Result<String,String>`, `delete(rel) -> Result<(),String>`.
  - `FileRow { rel, label, kind: FileRowKind, depth, expanded }`,
    `FileRowKind::{Dir,File,Symlink,Truncated,Error}`,
    `FilePreview { rel, bytes, lines, binary, truncated, invalid_utf8 }`.

- [ ] **Step 1: Write failing files tests**

Add `file_tree_sorts_dirs_before_files_and_skips_state_dirs`,
`file_tree_show_all_includes_state_dirs_but_mutations_stay_refused`,
`file_tree_never_follows_symlinks_or_relative_symlink_parents`,
`file_tree_lists_non_utf8_names_as_inert_error_rows`,
`file_tree_caps_directory_entries`, `file_tree_refresh_preserves_existing_expansion`,
`file_preview_caps_oversized_via_limited_read`,
`file_preview_marks_invalid_utf8_and_binary`,
`file_preview_rejects_escape_paths`,
`file_create_validates_single_component_and_refuses_existing`,
`file_create_dir_refuses_existing_and_symlink_parent`,
`file_rename_noreplace_refuses_existing_and_protected_paths`,
`file_delete_refuses_protected_dirs_and_handles_file_or_recursive_dir`.
Assert `.git/.polyorch/.pixi` hidden when show_all=false, listed when true, but all
create/rename/delete inside them rejected even show_all=true; symlinks inert including
relative symlink parent; non-UTF8 name inert error row; 2001 entries -> 2000 + Truncated;
preview uses limited read; invalid UTF-8 flagged; binary NUL; invalid names rejected;
create/rename no-overwrite; protected dir delete rejected; recursive dir delete works.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_files -- --test-threads=1`
Expected: failure (missing module).

- [ ] **Step 2: Implement `tui_files.rs`**

Use only Task 0 strict primitives via `self.root`; root open from caller; show_all flag;
protected dirs check helper for all mutations; names single UTF-8 component without
`/`,`\`, NUL, controls, `.`, `..`; row refresh updates expanded paths; preview memory-
only; no TUI writes outside FileTree methods.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_files -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_files.rs crates/polyorch-cli/src/main.rs && git commit -s -m "feat(tui): add files tree, preview, and operations"`

---

### Task 3: Bounded edit session: drafts, EOL/UTF-8 fidelity, undo/redo, conflict-safe save (P3)

**Files:**
- Create: `crates/polyorch-cli/src/tui_edit.rs`
- Modify: `crates/polyorch-cli/src/main.rs`
- Test: unit tests in `tui_edit.rs` (`--bin polyorch`)

**Interfaces:**
- Consumes: Task 0 `FsRoot` strict primitives; `FILE_PREVIEW_LIMIT_BYTES` cap.
- Produces:
  - `EDIT_LIMIT_BYTES=262144`, `UNDO_STEP_LIMIT=64`, `UNDO_BYTE_LIMIT=1048576`,
    `LineEnding::{Lf,CrLf}`.
  - `EditSession { rel: Option<String>, parent: Option<String>, name: Option<String>,
    new_file: bool, original_bytes, line_ending, had_final_newline, lines, cursor_row,
    cursor_col, dirty, undo, redo }` with `open(root, rel)`, `new_file(parent, name)`,
    editing methods (`insert_char`, `insert_newline`, `backspace`, `delete_forward`,
    `move_left/right/up/down`, `home`, `end`, `page_up/page_down`, `undo`, `redo`,
    `text`, `save(root)`, `is_dirty`, `rename_target(new_rel)`).

- [ ] **Step 1: Write failing edit tests**

Add `edit_open_rejects_binary_oversized_invalid_utf8_and_mixed_newlines`,
`edit_new_draft_discard_creates_no_file`, `edit_new_draft_first_save_is_exclusive`,
`edit_open_save_unchanged_preserves_bytes_lf_crlf_and_final_newline`,
`edit_crlf_and_no_final_newline_preserved_after_edit`,
`edit_insert_delete_newline_cursor_char_columns_and_overflow_wrap`,
`edit_undo_redo_and_bounds`, `edit_save_preserves_0444_0755_plain_mode_bits`,
`edit_save_rejects_external_change_and_deleted_file`,
`edit_rename_target_updates_rel_and_parent`, `edit_rejects_escape_paths`.
Assert new draft save creates only then, existing hostile target fails without overwrite;
open→save exact bytes for LF/CRLF/no final newline/unmodified; edited CRLF remains CRLF;
mixed LF/CRLF or lone CR rejected; invalid UTF-8/binary/oversized rejected; undo/redo
caps; 0444 stays 0444; external write/delete -> conflict error disk unchanged; rename
target updates rel; escape path errors.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_edit -- --test-threads=1`
Expected: failure.

- [ ] **Step 2: Implement `tui_edit.rs`**

Store raw original bytes + detected uniform EOL + final newline; convert to lines on open
only for valid UTF-8; cursor col char index; helper methods clamp; snapshot undo/redo;
new draft has parent/name and no disk access; save new via `create_file_exclusive` (LF
default, final newline only if buffer ends with newline); save existing re-reads limited
bytes and compares original; conflict error no write; on success
`write_file_exact_mode(rel, bytes, mode & 0o777, true)`; update original bytes/dirty;
`rename_target` updates rel/parent/name.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_edit -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_edit.rs crates/polyorch-cli/src/main.rs && git commit -s -m "feat(tui): add bounded edit session"`

---

### Task 4: App state, gates, rendering, modals, modals/guards, root and cache (P1/P4/P5)

**Files:**
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs`
- Test: unit tests in `tui_fullscreen.rs` (`--bin polyorch`)

**Interfaces:**
- Consumes: Tasks 0-3; existing `query_data`, `WorkspaceModel`, `LogBuffer`,
  `sanitize_terminal_text`, canonical workspace root helper.
- Produces: App fields from DESIGN (`edit_enabled`, `show_all`, `panel`, `files`,
  `files_error`, `files_selection`, `files_scroll`, `files_filter_query/active`,
  `preview_cache: Option<(String, Result<FilePreview,String>)>`, `main_view`, `main_scroll`,
  `main_wrap`, `edit`, `last_navigator`, modal enums); `build_file_tree(flags)` reusing
  canonicalized root; `resolve_unsaved(pending_action)`; exact renderers for four panes,
  modes, edit cursor, markers, state/mode indicators.

- [ ] **Step 1: Write failing render/state/guard tests**

Add `ide_render_shows_four_panes_titles_and_mode_indicators_at_100x30`,
`ide_workspace_selection_details_and_file_preview_switch_main`,
`ide_edit_gate_default_off_refuses_edit_create_rename_delete_via_all_entry_paths`,
`ide_edit_gate_toggle_and_dry_run_frozen_force_off`,
`ide_show_all_protected_dirs_read_only_and_dotfiles_preview_only`,
`ide_new_file_draft_discard_leaves_no_file_and_save_creates_exclusive`,
`ide_edit_renders_cursor_scrolls_wrap_to_keep_cursor_visible`,
`ide_unsaved_guard_covers_q_ctrl_c_esc_selection_refresh_ancestor_delete_run_palette_mouse_footer`,
`ide_guard_save_conflict_keeps_buffer_and_modal`,
`ide_rename_edited_file_and_ancestor_updates_edit_path`,
`ide_refresh_preserves_expansion_selection_cache_and_unchanged_edit`,
`ide_preview_cache_avoids_reread_and_clears_on_refresh_selection_change`,
`ide_file_root_matches_relative_and_symlinked_manifest_roots`,
`ide_collapse_and_maximize_render_rects_and_focus`,
`ide_tiny_modal_has_status_fallback_and_repeat_key_ignored`,
`ide_delete_confirm_recursive_and_cancel_keeps_file`. Assert gates/reasons, protected
dirs, new draft no file, cursor auto-scroll/wrap, guard every action (incl. Ctrl-C,
ancestor delete, palette/footer/mouse), conflict retains dirty, canonical root, modal
tiny fallback/repeat ignore, refresh/state preservation, 1x1/40x10 safety.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
Expected: failures for missing fields/renderers/contracts.

- [ ] **Step 2: Implement state/render/modals/guards**

Gate all writes behind `edit_enabled` and mode/protected checks; force false under
dry-run/frozen; canonical root helper; preview cache keyed by rel and invalidated on
selection/refresh/show_all/edit; Main render wraps display width with edit cursor
auto-scroll; modal precedence and PendingAction guards; Ctrl-C idle guard/while running
cancel; external signal loss boundary; delete confirm; refresh preserve; status shows
edit/show-all/max state.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_fullscreen.rs && git commit -s -m "feat(tui): add IDE state, gates, and modals"`

---

### Task 5: Final keymap, execution context, mouse/filter/footer/palette parity (P1/P5/P6)

**Files:**
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs`
- Test: unit tests in `tui_fullscreen.rs` (`--bin polyorch`)

**Interfaces:**
- Consumes: Task 4 App/modal/layout state and existing `ACTIONS`/mouse/filter/palette.
- Produces: `execution_context(&App) -> Result<Selection, &'static str>`, full final
  keymap, registry actions `files.toggle_edit`, `files.new_file`, `files.new_folder`,
  `files.rename`, `files.delete`, `files.edit`, `files.toggle_show_all`,
  `view.toggle_sidebar`, `view.toggle_logs`, `view.maximize_pane`, `view.restore_layout`,
  `main.toggle_wrap`, `edit.save`, `edit.undo`, `edit.redo`; deterministic footer hints
  and palette context ordering/enablement; named-pane mouse hit/scroll.

- [ ] **Step 1: Write failing interaction tests**

Add `ide_ctrl_e_toggles_edit_gate_and_refuses_when_dry_run_frozen`,
`ide_ctrl_b_ctrl_j_plus_underscore_update_layout_and_focus`,
`files_keys_expand_open_new_rename_delete_show_all_and_edit`,
`main_escape_precedence_and_edit_enter`,
`edit_mode_owns_text_and_blocks_help_palette_filter_layout_execution_keys`,
`edit_ctrl_s_ctrl_z_ctrl_y_and_normal_ctrl_z_suspend`,
`execution_context_only_workspace_or_main_details_and_cancel_global`,
`ide_mouse_hidden_rects_modal_swallow_wheel_scrollbar_drag_cancel`,
`footer_help_palette_deterministic_hints_enablement_and_no_mouse_parity`.
Assert `b/t/p/r/c` from Files/Main-file/Edit/Logs does not run and gives reason, from
Workspace/Main-Details runs; `x`/Ctrl-C cancel while running globally; `Ctrl-E` gate;
`+`/`_`/Ctrl-B/Ctrl-J; Files operations require gate; modal click swallowing/zero rects;
footer exact tokens/states for 100x30/60x18/40x10; palette ordering/action reasons; no
digits; `--no-mouse` complete.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
Expected: failures for missing dispatch/actions.

- [ ] **Step 2: Implement dispatch/context/registry/mouse/footer**

Implement mode precedence from DESIGN; `execution_context` shared by keys/palette/footer;
Edit mode suppresses normal shortcuts/help/palette/filter/layout keys; mouse hit only
visible named rects and modal swallows; scrollbar drag cancels on all new state changes;
footer token tables deterministic; palette enablement/context order; `?` help content
mirrors keys; status indicators edit/show-all/layout.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_fullscreen.rs && git commit -s -m "feat(tui): add IDE keys, context, and mouse parity"`

---

### Task 6: PTY migration, docs/help, planted negative proofs, full gates

**Files:**
- Modify: `crates/polyorch-cli/tests/tui_exec.rs`, `tests/tui_view.rs`,
  `docs/derived/cli.md`, `docs/tutorials.md`, `docs/derived/outline.md`,
  `docs/plans/README.md`
- Create: `docs/governance/tui-ide-layout-evidence.md`
- Test: PTY, `tui_view`, core/CLI/workspace suites

**Interfaces:**
- Consumes: implemented Tasks 0-5; existing PTY helper/screen parser; local
  `ide_rect(w,h,state)` helper mirroring pinned geometry.
- Produces: migrated PTY tests, docs/help contract, evidence and negative proofs.

- [ ] **Step 1: Add PTY/doc failing tests and migrate old assertions**

Add PTY `tty_fullscreen_ide_layout_navigation_preview_mouse_and_toggles`,
`tty_fullscreen_edit_save_new_rename_delete_and_unsaved_guard`,
`tty_fullscreen_no_mouse_and_tiny_modal_fallback`,
`tty_fullscreen_resize_ide_to_compact_and_back_focus`. Explicitly update existing tests
asserting old Focus/Tab order (`Targets -> Details -> Logs`), `LayoutMode::Wide`,
`Ctrl-Z` suspend in every mode, and hardcoded 100x30 coordinates; add local `ide_rect`
helper; test relative/symlinked manifest root PTY; assert `tui_view` doc markers:
Workspace+Files sidebar, context Main Details/File/Edit, bottom Logs, edit/show-all
defaults off, protected state dirs, dry-run/frozen lock, new draft save, EOL/UTF-8
fidelity, collapse/maximize keys, execution context, no copy/move/external editor/
plugin/digit claims.

Run:
`cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1`
`cargo test --locked -p polyorch-cli --test tui_view -- --test-threads=1`
Expected: red until implementation/docs complete.

- [ ] **Step 2: Update docs/help and record single-defect negative proofs**

Update `docs/derived/cli.md` TUI contract including credential wording (TUI never reads
task/provider/plugin credentials; selected local files shown/edited in memory only, never
logged), `docs/tutorials.md`, `docs/derived/outline.md`, plan index; write
`docs/governance/tui-ide-layout-evidence.md` with exact commands/tests and plant-observe-
revert for: edit gate refusal (keyboard/palette/footer/mouse), dry-run/frozen refusal,
protected `.git` mutation refusal, Show-all visibility, symlink relative parent refusal,
exclusive create/rename no-overwrite, exact mode preservation (0444/0755), binary/
invalid UTF-8/oversized rejection, mixed newline rejection, conflict save refusal,
new draft discard no file, unsaved guard paths (incl Ctrl-C/ancestor delete), guard-save
conflict retention, rename edit path update, root resolution (relative/symlink manifest),
layout toggle/maximize/focus restore/fallback Tab, execution-context refusal, modal
click swallow/repeat ignore/tiny fallback, footer/palette/no-mouse parity, terminal
sanitization in preview/edit/filenames, preview cache invalidation. Add command checks
for no new dependency/no new `#[ignore]`.

Run targeted tests -> PASS.

- [ ] **Step 3: Full gates and commit**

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
`git add crates/polyorch-cli/tests/tui_exec.rs crates/polyorch-cli/tests/tui_view.rs docs/derived/cli.md docs/tutorials.md docs/derived/outline.md docs/plans/README.md docs/governance/tui-ide-layout-evidence.md && git commit -s -m "test(tui): cover IDE layout, files, and editing"`

## Acceptance Matrix

| ID | Requirement | Evidence | Task |
| :--- | :--- | :--- | :--- |
| I0 | Strict/bounded/exclusive/exact-mode/no-replace FsRoot primitives | Task 0 core tests | 0 |
| I1 | Geometry, PanelState collapse/maximize/focus, fallback Tab | Task 1 tests | 1 |
| I2 | Files tree/preview/Show all/protected dirs/file ops strict confinement | Task 2 tests | 2 |
| I3 | Draft-only new files, EOL/UTF-8 fidelity, undo/redo caps, conflict save | Task 3 tests | 3 |
| I4 | App gates, render, modals/guards, root, preview cache, cursor wrap | Task 4 tests | 4 |
| I5 | Final keymap, execution context, mouse/filter/footer/palette, no-mouse | Task 5 tests | 5 |
| I6 | PTY migration, docs/help truthfulness, negative proofs, full gates | Task 6 tests/evidence/gates | 6 |

## Self-Review

- **Spec coverage:** P1-P6 and layout 1-6a map to Tasks 0-5; every panel Blocking/High
  finding maps to an interface/test in Tasks 0-6; deferred items excluded.
- **Step scan:** steps name exact test/command, file, interface, or commit; no `--lib`
  command for bin-only `polyorch-cli`; no placeholder "handle edge cases".
- **Type consistency:** FsRoot types/methods, `PanelState`, `FileTree`, `EditSession`,
  `App` fields, `PendingAction`, keymap/actions match DESIGN.
- **Review Focus:** five failure classes each have named tests across Tasks 0-6.
- **Proportion:** plan carries decisions/interfaces/tests, not implementation bodies.
