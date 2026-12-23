# TUI IDE Layout Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use parallel-subagent-delivery (recommended, for multi-task dispatch) or executing-plans (inline) to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the current three-column TUI with an adjudicated, responsive IDE-like workbench: Workspace over Files in a sidebar, one context-driven Main (Details / file preview / edit), bottom Logs, optional Show all and Edit controls, and collapse/maximize layout controls.

**Architecture:** One pure layout module (`PaneId`, `PanelState`, `LayoutAreas`) owns deterministic geometry including sidebar/log visibility and maximized pane; `tui_files.rs` owns a lazy `FsRoot`-confined read/write file tree and bounded previews; `tui_edit.rs` owns a bounded text edit session with undo/redo, conflict-checked atomic save, and unsaved-change protection; `tui_fullscreen.rs` owns App state, rendering, input/mouse/footer/palette, and modals. Query/execution engine and line-mode fallback stay unchanged.

**Tech Stack:** Rust 2021/MSRV 1.85, existing `ratatui 0.29` / `crossterm 0.28.1` re-export, existing `polyorch-core::fs::FsRoot`, existing `unicode-width 0.2`; no new dependency.

**Spec:** [`./DESIGN.md`](./DESIGN.md) (community practice, three lenses, adjudications 1-6a, architecture, security and keymap).

> **Status: adjudicated, 2026-12-23; implementation not authorized yet.** The eight
> rulings in DESIGN.md are resolved; wait for explicit user approval to execute. If any
> ruling changes, update this plan before coding.

## Global Constraints

- Work on branch `next`; no push, public release, or remote CI claim; commits use
  `git commit -s` and C9 shape (`type(scope): lowercase imperative`, <=72 chars, body
  lines <=72). All repo artifacts are English (C4); chat may be Chinese.
- Keep the TUI a thin frontend: reuse `query_data` and existing CLI execution engine;
  no duplicate scheduler, credentials, redaction, or execution path; TUI launches only
  the current `polyorch` executable; no arbitrary shell or external `$EDITOR`.
- Every Files read/write uses existing `polyorch_core::fs::FsRoot`; no `std::fs` writes,
  no symlink following, no new crate. Default startup state is read-only with Show all
  and Edit both off; layout state is in memory only (no config/lock/local-state schema
  changes).
- Selected scope (ruling 4a): edit existing/new UTF-8 text files <=262144 bytes with
  basic undo/redo; create file/folder; rename; confirmed delete; NO copy/move/paste,
  trash/delete undo, tabs/splits, syntax highlighting, formatting, search/replace, or
  external editor.
- Layout limits (rulings 6/6a): Ide only when `w >= 100 && body_h >= 18`;
  `sidebar_w = clamp(floor(w*30/100), 28, 48)`, `workspace_h = floor(body_h*55/100)`,
  `main_h = floor(body_h*60/100)`; `Ctrl-B` sidebar toggle, `Ctrl-J` logs toggle, `+`
  maximize focused pane, `_` restore; toggles apply only in Ide, never persisted.
- Keymap (rulings 5/6a): no digit pane jumps; existing Normal keys (`b/t/p/r/c`, `x`,
  `/`, `?`, `q`, `:`, `Ctrl-P`, `F5`, `Ctrl-R`, `Tab`, `BackTab`) preserved outside Edit
  and prompt modes; inside Edit, `Ctrl-Z/Ctrl-Y` are undo/redo and the outer Ctrl-Z
  suspend remains only in Normal mode.
- Caps: `FILE_PREVIEW_LIMIT_BYTES = 262_144`, `EDIT_LIMIT_BYTES = 262_144`,
  `FILE_ENTRY_LIMIT = 2000`, `UNDO_STEP_LIMIT = 64`, `UNDO_BYTE_LIMIT = 1_048_576`;
  hidden dirs `.git`, `.polyorch`, `.pixi` skipped unless Show all is on; symlinks always
  inert; preview/edit content never enters Logs/events/provenance/status.
- `--plain`, non-TTY, disabled, and CI gates keep exact existing behavior; `--no-mouse`
  and `--no-color` parity remain mandatory; no new `#[ignore]`.

## Review Focus

1. **Write safety:** read-only default cannot write/create/rename/delete; symlinks and
   escaped paths stay confined; oversized/binary files cannot edit; save detects external
   changes and never silently overwrites; create/rename never overwrite; delete requires
   confirmation; new-content never leaks into logs/provenance.
2. **Unsaved-change protection:** dirty buffer triggers Save/Discard/Cancel on Esc,
   selection change, refresh, rename/delete of the edited file, execution start, and
   quit; cancel restores exactly; discard leaves disk unchanged; save clears dirty.
3. **Layout state and focus:** hide/show sidebar/logs and maximize/restore produce valid
   nonzero rects or zero hidden rects, keep focus visible, restore previous focus, and
   ignore/retain state across fallback resize without panics or click traps.
4. **File operations:** create file/folder/rename/delete under selected directory or
   parent keep tree expansion/selection sane, reject invalid names/conflicts, handle
   recursive delete confirmation, and refresh preview/edit state correctly.
5. **Regression and parity:** existing Workspace details/filter/execution/cancel/log
   follow/wrap/scrollbar/PTY behavior, `--no-mouse`, `--no-color`, small-terminal and
   1x1 safety, plus docs/help/footer/palette truthfulness remain intact.

## File Structure

- Create `crates/polyorch-cli/src/tui_layout.rs`: pure `PaneId`, `PanelState`,
  `LayoutMode`, `LayoutAreas`, geometry/visibility/focus-cycle helpers.
- Create `crates/polyorch-cli/src/tui_files.rs`: lazy `FileTree`, file operations, and
  bounded `FilePreview` through `FsRoot`.
- Create `crates/polyorch-cli/src/tui_edit.rs`: `EditSession` text buffer, cursor,
  undo/redo, conflict-checked atomic save.
- Modify `crates/polyorch-cli/src/main.rs`: register `mod tui_layout; mod tui_files;
  mod tui_edit;`.
- Modify `crates/polyorch-cli/src/tui_fullscreen.rs`: App state, render, modals, input,
  mouse, footer/palette, filters, unsaved guard, refresh, docs/help markers.
- Modify `crates/polyorch-cli/tests/tui_exec.rs`: PTY parity/geometry/edit/layout tests.
- Modify `docs/derived/cli.md`, `docs/tutorials.md`, `docs/derived/outline.md`,
  `docs/plans/README.md`; create `docs/governance/tui-ide-layout-evidence.md`.
- No changes to core crates, adapters/providers, config/lock schemas, or line mode.

---

### Task 1: Extract layout and add IDE geometry, visibility, and maximize state

**Files:**
- Create: `crates/polyorch-cli/src/tui_layout.rs`
- Modify: `crates/polyorch-cli/src/main.rs`, `crates/polyorch-cli/src/tui_fullscreen.rs`
- Test: unit tests in `tui_layout.rs`

**Interfaces:**
- Consumes: `ratatui::layout::{Constraint, Direction, Layout, Rect}`.
- Produces:
  - `pub(crate) enum PaneId { Workspace, Files, Main, Logs }` with
    `pub(crate) fn index(self) -> usize`,
    `pub(crate) fn is_visible(self, mode: LayoutMode, state: PanelState) -> bool`,
    `pub(crate) fn cycle_visible(self, mode: LayoutMode, state: PanelState, forward:
    bool) -> PaneId`.
  - `pub(crate) struct PanelState { pub sidebar_visible: bool, pub logs_visible: bool,
    pub maximized: Option<PaneId> }` with `Default` = `true/true/None`.
  - `pub(crate) enum LayoutMode { Ide, Compact, Stacked, Single }`.
  - `pub(crate) struct LayoutAreas { pub header: Rect, pub body: Rect,
    pub footer_status: Option<Rect>, pub footer_hints: Option<Rect>,
    pub panes: [Rect; 4], pub inner: [Rect; 4], pub mode: LayoutMode }` with
    `pub(crate) fn pane(&self, id: PaneId) -> Rect`, `inner_pane(&self, id) -> Rect`.
  - `pub(crate) fn layout_areas(area: Rect, focus: PaneId, state: PanelState) ->
    Option<LayoutAreas>`; `pub(crate) fn pane_inner(outer: Rect) -> Rect`.
  - `pub(crate) fn normalize_focus(focus: PaneId, mode: LayoutMode, state: PanelState)
    -> PaneId` (hidden/maximized panes map to a visible fallback: Maximized -> itself,
    hidden sidebar/logs -> Main, fallback Files -> Workspace).

- [ ] **Step 1: Write failing geometry/state tests**

Add `ide_layout_geometry_at_100x30`, `ide_layout_boundary_requires_100x23_or_higher`,
`ide_layout_hides_files_in_compact_stacked_single`,
`ide_sidebar_toggle_expands_main_and_logs`, `ide_logs_toggle_expands_main`,
`ide_both_hidden_main_fills_body`, `ide_maximize_focused_pane_and_restore`,
`ide_maximize_preserves_collapse_flags`, `ide_fallback_retains_state_for_resize`, and
`focus_cycle_skips_hidden_panes`. Assert at normal `100x30`:
Workspace `(0,3,30,13)`, Files `(0,16,30,12)`, Main `(30,3,70,15)`, Logs
`(30,18,70,10)`; sidebar hidden gives Workspace/Files `Rect::ZERO` and Main width 100;
logs hidden gives Logs zero and Main height 25 (right region) / sidebar full height;
maximized Logs gives Main `Rect::ZERO` and Logs full body; `+`/`_` round-trip restores
normal; 99x30 and 100x22 are not Ide; 1x1/0x0 safe.

Run: `cargo test --locked -p polyorch-cli --lib tui_layout -- --test-threads=1`
Expected: compile/test failure (missing module/types).

- [ ] **Step 2: Implement `tui_layout.rs` and migrate `Focus` to `PaneId`**

Implement exact formulas and state rules from DESIGN; replace `Focus` references with
`PaneId`; keep header/footer exact D81 formulas; single mode focuses visible pane only;
on fallback resize normalize focus without mutating state; preserve existing compact/
stacked/single behavior for Workspace/Main/Logs (Panels named by `PaneId`).

Run: `cargo test --locked -p polyorch-cli --lib tui_layout -- --test-threads=1` and
`cargo test --locked -p polyorch-cli --lib tui_fullscreen -- --test-threads=1`
Expected: PASS after updating layout-index references to named panes.

- [ ] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_layout.rs crates/polyorch-cli/src/main.rs crates/polyorch-cli/src/tui_fullscreen.rs && git commit -s -m "feat(tui): add IDE layout and panel state"`

---

### Task 2: Add lazy FsRoot Files model, bounded preview, and file operations

**Files:**
- Create: `crates/polyorch-cli/src/tui_files.rs`
- Test: unit tests in `tui_files.rs` using unique temp dirs

**Interfaces:**
- Consumes: `polyorch_core::fs::{FsRoot, FileKind, StatInfo}`.
- Produces:
  - `pub(crate) const FILE_PREVIEW_LIMIT_BYTES: u64 = 262_144;`
  - `pub(crate) const FILE_ENTRY_LIMIT: usize = 2000;`
  - `pub(crate) struct FileTree` with `open(root: impl AsRef<Path>) -> Result<Self,
    String>`, `rows() -> &[FileRow]`, `toggle(&mut self, rel: &str) -> Result<(),
    String>`, `set_expanded(&mut self, rel: &str, expanded: bool) -> Result<(),
    String>`, `refresh(&mut self) -> Result<(), String>`,
    `set_show_all(&mut self, show_all: bool) -> Result<(), String>`,
    `preview(&self, rel: &str) -> Result<FilePreview, String>`,
    `create_file(&mut self, parent_dir: &str, name: &str) -> Result<String, String>`,
    `create_dir(&mut self, parent_dir: &str, name: &str) -> Result<String, String>`,
    `rename(&mut self, rel: &str, new_name: &str) -> Result<String, String>`,
    `delete(&mut self, rel: &str) -> Result<(), String>`.
  - `pub(crate) struct FileRow { pub rel, pub label, pub kind: FileRowKind, pub depth:
    usize, pub expanded: bool }`; `pub(crate) enum FileRowKind { Dir, File, Symlink,
    Truncated, Error }`.
  - `pub(crate) struct FilePreview { pub rel: String, pub bytes: u64, pub lines:
    Vec<String>, pub binary: bool, pub truncated: bool }`.

- [ ] **Step 1: Write failing tree/preview/file-operation tests**

Add `file_tree_sorts_dirs_before_files_and_skips_state_dirs`,
`file_tree_show_all_includes_hidden_and_state_dirs`,
`file_tree_never_follows_symlinks`, `file_tree_caps_directory_entries`,
`file_tree_refresh_preserves_existing_expansion`,
`file_preview_caps_oversized_before_read`, `file_preview_detects_binary_and_lossy_utf8`,
`file_preview_rejects_escape_paths`, `file_create_validates_single_component_names`,
`file_create_file_and_dir_do_not_overwrite_existing`,
`file_rename_rejects_existing_target_and_updates_rows`,
`file_delete_confined_and_recursive_directory_removes_tree`, and
`file_operations_refuse_symlink_escape`. Assert hidden dirs skipped by default and
included with Show all; symlink inert/never read; 2001 entries -> 2000 + Truncated;
oversized file returns truncated marker without read; binary NUL -> binary; invalid
names (`""`, `"."`, `".."`, `"a/b"`, `"a\\b"`, control, NUL) rejected; create/rename
never overwrite; delete uses FsRoot and removes file/recursive dir; escape paths error.

Run: `cargo test --locked -p polyorch-cli --lib tui_files -- --test-threads=1`
Expected: compile/test failure.

- [ ] **Step 2: Implement `tui_files.rs`**

Use only `FsRoot::{stat, read_dir, read_file, write_file_with_mode, mkdir, remove,
remove_dir_all, rename}`; `create_file` rejects existing target with `replace=false` and
mode 0644; `create_dir` rejects existing; `rename` rejects existing target
(`replace=false`); `delete` handles file vs dir; lazy load expanded dirs; no writes in
`open/refresh/preview/set_show_all/toggle`; all operations update rows/expansion
consistently.

Run: `cargo test --locked -p polyorch-cli --lib tui_files -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_files.rs crates/polyorch-cli/src/main.rs && git commit -s -m "feat(tui): add files tree and operations"`

---

### Task 3: Add bounded edit session with undo/redo and conflict-checked save

**Files:**
- Create: `crates/polyorch-cli/src/tui_edit.rs`
- Test: unit tests in `tui_edit.rs`

**Interfaces:**
- Consumes: `polyorch_core::fs::FsRoot`, `FILE_PREVIEW_LIMIT_BYTES` (same 262144 cap).
- Produces:
  - `pub(crate) const EDIT_LIMIT_BYTES: u64 = 262_144;`
  - `pub(crate) const UNDO_STEP_LIMIT: usize = 64;`
  - `pub(crate) const UNDO_BYTE_LIMIT: usize = 1_048_576;`
  - `pub(crate) struct EditSession { pub rel: String, original_bytes: Vec<u8>,
    lines: Vec<String>, cursor_row: usize, cursor_col: usize, dirty: bool, undo:
    Vec<Vec<String>>, redo: Vec<Vec<String>> }` with:
    `pub(crate) fn open(root: &FsRoot, rel: &str) -> Result<Self, String>`,
    `insert_char(&mut self, ch: char)`, `insert_newline(&mut self)`,
    `backspace(&mut self)`, `delete_forward(&mut self)`, `move_left(&mut self)`,
    `move_right(&mut self)`, `move_up(&mut self)`, `move_down(&mut self)`,
    `home(&mut self)`, `end(&mut self)`, `page_up(&mut self, viewport: usize)`,
    `page_down(&mut self, viewport: usize)`, `undo(&mut self) -> bool`,
    `redo(&mut self) -> bool`, `text(&self) -> String`,
    `save(&mut self, root: &FsRoot) -> Result<(), String>`, `is_dirty(&self) -> bool`.

- [ ] **Step 1: Write failing edit tests**

Add `edit_session_rejects_binary_oversized_and_missing_files`,
`edit_session_insert_delete_newline_and_cursor_movement`,
`edit_session_undo_redo_and_limits`,
`edit_session_save_preserves_mode_and_clears_dirty`,
`edit_session_save_rejects_external_change_without_writing`,
`edit_session_save_handles_deleted_file_as_conflict`, and
`edit_session_new_empty_file_edits_and_saves`. Assert binary/NUL and >262144 bytes
rejected; inserting chars/Enter/Backspace/Delete/moves matches expected text/cursor;
undo/redo round-trip and cap enforced; save preserves file mode, clears dirty; external
write between open and save returns conflict and disk retains external bytes; deleted
file returns conflict; new empty file save works and content matches.

Run: `cargo test --locked -p polyorch-cli --lib tui_edit -- --test-threads=1`
Expected: compile/test failure.

- [ ] **Step 2: Implement `tui_edit.rs`**

Store original bytes from `read_file`; snapshot lines before edits for undo (push to
undo, clear redo; drop oldest when >64 or serialized bytes >1 MiB); save re-reads current
file via FsRoot and compares with `original_bytes`; on mismatch/error returns conflict
message; on success `stat` mode and `write_file_with_mode(rel, text.as_bytes(), mode,
true)`, update original bytes, clear dirty; cursor clamped to valid row/col; lossy UTF-8
for preview/open? reject invalid UTF-8 or use lossy? contract: only valid UTF-8 editable;
use `String::from_utf8` and error on invalid; binary reject; undo/redo flags.

Run: `cargo test --locked -p polyorch-cli --lib tui_edit -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_edit.rs crates/polyorch-cli/src/main.rs && git commit -s -m "feat(tui): add edit session and save guard"`

---

### Task 4: Integrate App state, rendering, modals, and dirty-content guards

**Files:**
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs`
- Test: unit tests in `tui_fullscreen.rs`

**Interfaces:**
- Consumes: Tasks 1-3 (`PaneId`, `PanelState`, `LayoutAreas`, `FileTree`,
  `EditSession`, existing `WorkspaceModel`, `DetailInfo`, `LogBuffer`, `find_manifest`,
  `query_data`, `sanitize_terminal_text`).
- Produces:
  - `enum MainView { Details, File(String) }`; App fields `panel: PanelState`,
    `show_all: bool`, `files: Option<FileTree>`, `files_error: Option<String>`,
    `files_selection: Option<String>`, `files_scroll: usize`, `files_filter_query:
    String`, `files_filter_active: bool`, `main_view: MainView`, `main_scroll: usize`,
    `main_wrap: bool`, `edit: Option<EditSession>`, `last_navigator: PaneId`, plus
    modal state for `FilePrompt` (new file/folder/rename), delete confirmation, and
    unsaved Save/Discard/Cancel.
  - `fn build_file_tree(flags: &Flags) -> Result<FileTree, String>` using
    `find_manifest(flags.manifest.as_deref())` parent directory; `fn main_lines(app:
    &App, width: u16) -> Vec<String>` dispatch Details / File preview / Edit buffer
    with markers; `fn edit_dirty(app: &App) -> bool`.
  - Rendering functions render `Workspace`, `Files`, `Main`, `Logs` by `PaneId`; titles
    `Workspace Outline`, `Files`, `Details: <selector>` / `File: <rel>` / `EDIT: <rel>
    *`, `Logs (N lines)`; scrollbars per overflowing pane; hidden panes zero rect; edit
    cursor visible; binary/oversized/large/truncated/error markers; unsaved prompt and
    delete/new/rename modals use existing popup geometry/sanitization.

- [ ] **Step 1: Write failing render/state/modal tests**

Add `ide_render_shows_four_panes_and_titles_at_100x30`,
`ide_workspace_selection_shows_details_and_file_selection_switches_preview`,
`ide_edit_mode_renders_cursor_and_dirty_marker`,
`ide_show_all_toggle_reloads_files_visibility`,
`ide_collapse_and_maximize_render_expected_rects`,
`ide_new_file_folder_rename_delete_modals_update_tree`,
`ide_delete_requires_confirmation_and_cancel_keeps_file`,
`ide_unsaved_guard_blocks_switch_refresh_delete_run_and_quit`, and
`ide_refresh_preserves_files_expansion_selection_and_edit_state`. Assert dirty prompt
appears for each guarded action; Cancel returns unchanged; Discard leaves disk
unchanged; Save writes via EditSession; deleting recursive dir requires second confirm
text; refresh failure keeps old model/tree; binary/oversized preview markers; 1x1/40x10
safe.

Run: `cargo test --locked -p polyorch-cli --lib tui_fullscreen -- --test-threads=1`
Expected: failures for missing fields/modals/render.

- [ ] **Step 2: Implement App state, render, modals, refresh, guards**

Build FileTree after Workspace preflight; default `show_all=false`, `edit=None`;
Workspace selection -> MainView::Details; Files selection -> MainView::File; `e` opens
EditSession; new file creates via FileTree then opens EditSession; modal flow exact
from DESIGN; guard helper `resolve_unsaved(action)` used before every guarded transition;
delete confirmation requires explicit confirm; refresh reloads tree preserving expanded
paths/selection and keeps edit buffer if file unchanged; keep Logs/events/provenance free
of preview/edit text; layout toggles update `PanelState` and normalize focus.

Run: `cargo test --locked -p polyorch-cli --lib tui_fullscreen -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_fullscreen.rs && git commit -s -m "feat(tui): render IDE panes and edit modals"`

---

### Task 5: Complete keymap, focus, mouse, filter, footer, and Action Palette integration

**Files:**
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs`
- Test: unit tests in `tui_fullscreen.rs`

**Interfaces:**
- Consumes: Task 1-4 state/layout/render, existing `ACTIONS` registry/filter/mouse/
  scrollbar/palette code.
- Produces: final keymap and registry actions from DESIGN (`files.open`,
  `files.new_file`, `files.new_folder`, `files.rename`, `files.delete`, `files.edit`,
  `files.toggle_show_all`, `view.toggle_sidebar`, `view.toggle_logs`,
  `view.toggle_maximize`, `main.toggle_wrap`, `edit.save`, `edit.undo`, `edit.redo`),
  Edit input mode, text-prompt modes, modal precedence, per-navigator filter, named-pane
  hit testing.

- [ ] **Step 1: Write failing interaction tests**

Add `ide_tab_cycle_and_hidden_pane_focus_fallback`,
`ide_ctrl_b_ctrl_j_maximize_restore_keys_update_layout`,
`files_keys_create_rename_delete_edit_and_show_all`,
`main_escape_precedence_and_edit_enter` ,
`edit_mode_keys_edit_undo_redo_save_and_escape_guard`,
`edit_mode_blocks_execution_shortcuts_and_normal_ctrl_z_still_suspends`,
`files_filter_matches_loaded_paths_and_esc_clears_only_target`,
`ide_mouse_focus_wheel_scrollbar_and_prompt_click_rules`, and
`ide_footer_hints_palette_actions_and_no_mouse_parity`. Assert no digit pane jumps;
`+`/`_`/Ctrl-B/Ctrl-J behavior; Files keys; `Enter`/Right/Left; prompts accept
text/Enter/Esc; edit mode types `b/t/p/r/c` as text; Ctrl-Z suspends outside edit,
undoes inside; filter per navigator; mouse clicks focus/panes/modal swallowed; footer
hints per focus; palette ordering includes new actions; `--no-mouse` still keyboard
complete.

Run: `cargo test --locked -p polyorch-cli --lib tui_fullscreen -- --test-threads=1`
Expected: failures for missing dispatch/actions.

- [ ] **Step 2: Implement dispatch, filter, registry, mouse, footer**

Route keys by mode precedence (unsaved/delete/prompt modals -> Help/Palette/Filter ->
Edit -> Normal); implement final keymap exactly from DESIGN; keep execution keys `b/t/
p/r/c` acting on Workspace selection in Normal, not in Edit/prompt/filter; update
`ACTIONS`/footer token plan/palette context order; add mouse hit testing for named pane
rects, zero hidden rects skipped, wheel hovered pane, scrollbar per pane, modal click
consumption; filter `/` targets focused Files vs Workspace preserving existing Main/Logs
behavior; update focus fallback and `last_navigator` on Esc.

Run: `cargo test --locked -p polyorch-cli --lib tui_fullscreen -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_fullscreen.rs && git commit -s -m "feat(tui): add IDE keys, mouse, and palette"`

---

### Task 6: Documentation, PTY coverage, evidence, negative proofs, and full gates

**Files:**
- Modify: `crates/polyorch-cli/tests/tui_exec.rs`
- Modify: `docs/derived/cli.md`, `docs/tutorials.md`, `docs/derived/outline.md`,
  `docs/plans/README.md`
- Create: `docs/governance/tui-ide-layout-evidence.md`
- Test: PTY, `tui_view` doc-contract, full workspace suites

**Interfaces:**
- Consumes: Tasks 1-5 behavior and existing PTY harness/screen parser.
- Produces: updated TUI contract docs/help markers and evidence with planted
  single-defect negative proofs.

- [ ] **Step 1: Add PTY and doc-contract failing tests**

Add PTY `tty_fullscreen_ide_layout_navigation_preview_mouse_and_toggles` (100x30 start;
four titles; Tab cycle; Ctrl-B/Ctrl-J/+_ layout; preview file; edit save; create/rename/
delete in temp workspace; q exits 0) and update existing 100x30 coordinate tests after
layout adoption. Update `tui_view` doc marker assertions for: left Workspace+Files,
context Main Details/File/Edit, bottom Logs, Show all/Edit defaults off, file operations,
collapse/maximize keys, unsaved/conflict rules, and no copy/move/external-editor/plugin
claims. Add negative-proof fixtures/tests for each safety rule before finalizing.

Run: `cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1` and
`cargo test --locked -p polyorch-cli --lib tui_view -- --test-threads=1`
Expected: red until implementation/docs complete.

- [ ] **Step 2: Update docs, help, and evidence**

Update `docs/derived/cli.md` TUI section with exact layout/state/keymap/files/edit/
safety contract; update `docs/tutorials.md`; update `docs/derived/outline.md`; update
plan index row; create `docs/governance/tui-ide-layout-evidence.md` recording exact
commands, PTY/unit outputs, and planted single-defect negative proofs observed red then
reverted green for: layout breakpoint/fallback, hidden Files focus, sidebar/logs
toggle, maximize/restore, read-only default write refusal, symlink escape, show-all
visibility, create/rename no-overwrite, delete confirmation, binary/oversize edit
rejection, conflict save refusal, unsaved prompt paths, undo/redo cap, footer/palette/
mouse parity.

Run: targeted tests -> PASS.

- [ ] **Step 3: Full gates and commit**

Run:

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

Expected: all PASS; no new `#[ignore]`; `status.md < 8000 B`; `AGENTS.md <= 16384 B`;
evidence updated.

Commit:

`git add crates/polyorch-cli/tests/tui_exec.rs docs/derived/cli.md docs/tutorials.md docs/derived/outline.md docs/plans/README.md docs/governance/tui-ide-layout-evidence.md && git commit -s -m "test(tui): cover IDE layout, files, and editing"`

## Acceptance Matrix

| ID | Requirement | Evidence | Task |
| :--- | :--- | :--- | :--- |
| I1 | Geometry, breakpoints, collapse/maximize state, focus fallback | Task 1 unit tests | 1 |
| I2 | Lazy tree, Show all, symlink/cap/preview, create/rename/delete via FsRoot | Task 2 unit tests | 2 |
| I3 | Bounded edit session, cursor, undo/redo caps, conflict save, mode preservation | Task 3 unit tests | 3 |
| I4 | Four-pane render, Main context, edit mode, modals, unsaved guards, refresh | Task 4 unit tests | 4 |
| I5 | Final keymap (no digits), Files/Main/Edit keys, mouse/filter/footer/palette, `--no-mouse` | Task 5 unit tests | 5 |
| I6 | PTY, docs truthfulness, planted negative proofs, full gates, no new deps/ignores | Task 6 tests/evidence/gates | 6 |

## Self-Review

- **Spec coverage:** DESIGN adjudications 1-6a map to Tasks 1-5; security/write rules
  map to Tasks 2-4 and negative proofs in Task 6; deferred scope stays out of tasks.
- **Step scan:** every step names concrete tests, interfaces, commands, or commit.
- **Type consistency:** `PaneId`/`PanelState`/`LayoutAreas`, `FileTree`/`FileRow`/
  `FilePreview`, `EditSession`, `MainView` names match DESIGN and later tasks.
- **Review Focus:** each of the five failure classes names tests across Tasks 1-6.
- **Proportion:** plan specifies interfaces/tests/boundaries; implementation bodies
  stay for the executor.
