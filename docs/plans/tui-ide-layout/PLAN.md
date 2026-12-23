# TUI IDE Layout Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use parallel-subagent-delivery (recommended, for multi-task dispatch) or executing-plans (inline) to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the current three-column TUI with a responsive IDE-like workbench: Workspace over Files in a left sidebar, a scrollable read-only Main text view (Details or file preview), and Logs beneath Main.

**Architecture:** Keep one pure layout function and named `PaneId` rects (`Workspace`, `Files`, `Main`, `Logs`), add a read-only lazy `FileTree`/`FilePreview` using existing `FsRoot`, drive Main from the active selection context, and preserve the existing query/execution engine and line-mode fallback. The wide IDE layout activates only at `w >= 100 && body_h >= 18`; compact/stacked/single fallbacks hide Files and retain the current three data sources.

**Tech Stack:** Rust 2021/MSRV 1.85, existing `ratatui 0.29` / `crossterm 0.28.1` re-export, existing `polyorch-core::fs::FsRoot`, existing `unicode-width 0.2`; no new dependency.

**Spec:** [`./DESIGN.md`](./DESIGN.md) (analysis, community practice, long-term lenses, proposed geometry and security boundaries).

> **Status: draft plan, 2026-12-23.** Do not implement until the open adjudications in
> DESIGN.md are walked and ruled and the user explicitly approves execution. Tasks below
> assume the recommended defaults; update exact thresholds/keys after rulings.

## Global Constraints

- Work on branch `next`; no push, public release, or remote CI claim; commits use
  `git commit -s` and C9 shape (`type(scope): lowercase imperative`, <=72 chars, body
  lines <=72).
- All repository artifacts are English (C4); chat may be Chinese.
- Keep the TUI a thin frontend: reuse `query_data` and the existing CLI execution engine;
  no duplicate scheduler, credentials, redaction, or execution path. No arbitrary shell
  or script input from new panes.
- Files are read only through `polyorch_core::fs::FsRoot` (`stat`, `read_dir`,
  `read_file`); no writes/renames/deletes, no symlink following, no new dependency.
- `--plain`, non-TTY, disabled, and CI gates keep exact existing behavior; `--no-mouse`
  and `--no-color` parity remains mandatory.
- No editor/save/LSP/debugger/plugin/dock/tab/persisted-layout scope; no new CLI flag or
  config schema in this pass.
- Layout limits: `FILE_PREVIEW_LIMIT_BYTES = 262_144`, `FILE_ENTRY_LIMIT = 2000`,
  hidden dirs `.git`, `.polyorch`, `.pixi`; `Ide` only when `w >= 100 && body_h >= 18`.
- Keep `keyboard-first + mouse parity`; all new mouse actions need keyboard equivalents;
  no hover/double-click-only behavior; right-click remains unimplemented unless ruled.
- Existing tests are contract evidence: update expected layout coordinates only where
  the new approved geometry changes them; never delete a regression assertion.

## Review Focus

1. **Narrow/transition behavior:** resizing from 100x30 Ide to 99x30/64x20/40x10 hides
   Files without panics, stale focus, or zero-size click traps; resizing back restores
   a valid visible focus and scroll clamp.
2. **Filesystem safety:** symlinks (including links to outside root), `.git`/`.polyorch`/
   `.pixi`, oversized files, binary files, invalid UTF-8/control bytes, and read errors
   never escape root or render raw terminal escapes; preview text never enters logs or
   provenance.
3. **State coherence:** selecting Workspace nodes and Files rows independently keeps
   workspace execution selection intact; refresh preserves expanded dirs/selection when
   paths still exist and leaves old state intact on failure.
4. **Interaction parity:** Tab/BackTab/mouse focus, scrollbars, wheel scrolling, `/`
   filter per navigator, Main wrap, footer hints/click hits, Action Palette ordering, and
   modal precedence all work in Ide and fallback modes.
5. **Logs/Details regression:** follow/anchor/wrap/scroll, cancel, details fields,
   execution feedback, `--no-mouse`/`NO_COLOR`, and small-terminal safety keep their
   previous behavior under the new rects.

## File Structure

- Create `crates/polyorch-cli/src/tui_layout.rs`: pure pane IDs, layout modes, named
  rect geometry, visible focus cycling, rect/inner helpers.
- Create `crates/polyorch-cli/src/tui_files.rs`: lazy read-only file tree and bounded
  preview model using `FsRoot`; pure tab/row helpers where practical.
- Modify `crates/polyorch-cli/src/main.rs`: register `mod tui_layout; mod tui_files;`.
- Modify `crates/polyorch-cli/src/tui_fullscreen.rs`: `App` state, Main content,
  render/hit testing/input/filter/footer/palette integration; remove moved layout code.
- Modify `crates/polyorch-cli/tests/tui_exec.rs`: PTY layout/navigation/mouse/preview
  scenarios and updated 100x30 coordinates.
- Modify `docs/derived/cli.md`, `docs/tutorials.md`, `docs/derived/outline.md` (TUI
  contract markers), `docs/plans/README.md` status when implemented, and create
  `docs/governance/tui-ide-layout-evidence.md`.
- No modification to `crates/polyorch-core`, adapters, providers, lock/config schemas,
  `--plain` line mode, or execution engine.

---

### Task 1: Extract layout and add the wide IDE geometry

**Files:**
- Create: `crates/polyorch-cli/src/tui_layout.rs`
- Modify: `crates/polyorch-cli/src/main.rs`, `crates/polyorch-cli/src/tui_fullscreen.rs`
- Test: unit tests in `tui_layout.rs` (or `tui_fullscreen.rs` re-exported test module)

**Interfaces:**
- Consumes: `ratatui::layout::{Constraint, Direction, Layout, Rect}`.
- Produces:
  - `pub(crate) enum PaneId { Workspace, Files, Main, Logs }` with
    `pub(crate) fn index(self) -> usize` and
    `pub(crate) fn is_visible(self, mode: LayoutMode) -> bool` and
    `pub(crate) fn cycle_visible(self, mode: LayoutMode, forward: bool) -> PaneId`.
  - `pub(crate) enum LayoutMode { Ide, Compact, Stacked, Single }`.
  - `pub(crate) struct LayoutAreas { pub header: Rect, pub body: Rect,
    pub footer_status: Option<Rect>, pub footer_hints: Option<Rect>,
    pub panes: [Rect; 4], pub inner: [Rect; 4], pub mode: LayoutMode }` with
    `pub(crate) fn pane(&self, id: PaneId) -> Rect` and `inner_pane(&self, id)`.
  - `pub(crate) fn layout_areas(area: Rect, focus: PaneId) -> Option<LayoutAreas>`.
  - `pub(crate) fn pane_inner(outer: Rect) -> Rect`.

- [ ] **Step 1: Write failing geometry/focus tests**

Add tests named `ide_layout_geometry_at_100x30`,
`ide_layout_boundary_requires_100x23_or_higher`,
`ide_layout_hides_files_in_compact_stacked_single`,
`focus_cycle_uses_only_visible_panes`, and update existing
`layout_responsive_boundaries` expectations. Assert at `Rect::new(0,0,100,30)`:
`panes[Workspace] = (0,3,30,13)`, `panes[Files] = (0,16,30,12)`,
`panes[Main] = (30,3,70,15)`, `panes[Logs] = (30,18,70,10)`, and all four inner
rects are `outer` deflated by 1 on each side. Assert 100x22 is not Ide, 99x30 is not
Ide, 120x40 is Ide with `sidebar_w = 36`, `workspace_h = 19`, `main_h = 20`; assert
Files is zero in fallback modes and Tab from Logs returns Workspace skipping hidden
Files.

Run: `cargo test --locked -p polyorch-cli --lib tui_layout -- --test-threads=1`
Expected: compile/test failure because the module/types do not exist.

- [ ] **Step 2: Implement `tui_layout.rs` and migrate `Focus`**

Use exact ratios from DESIGN: `sidebar_w = ((w as u32 * 30) / 100).clamp(28, 48) as
u16`, `workspace_h = (body_h as u32 * 55 / 100) as u16`, `main_h = (body_h as u32 *
60 / 100) as u16`; compute remaining heights by subtraction. Keep header/footer exact
D81 row logic. Replace `Focus::{Targets, Details, Logs}` with
`PaneId::{Workspace, Files, Main, Logs}` throughout `tui_fullscreen.rs` and tests; keep
single-mode focused pane behavior for visible panes; when focus is Files in a fallback
mode map to Workspace on layout.

Run: `cargo test --locked -p polyorch-cli --lib tui_layout -- --test-threads=1` and
`cargo test --locked -p polyorch-cli --lib tui_fullscreen -- --test-threads=1`
Expected: PASS (update `LayoutAreas` indexing references from `panes[0..2]`/`inner[0..2]`
to named pane access).

- [ ] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_layout.rs crates/polyorch-cli/src/main.rs crates/polyorch-cli/src/tui_fullscreen.rs && git commit -s -m "feat(tui): add IDE layout geometry"`

---

### Task 2: Add the read-only lazy Files model and bounded preview

**Files:**
- Create: `crates/polyorch-cli/src/tui_files.rs`
- Test: unit tests in `tui_files.rs` using `tempfile`-free unique temp dirs (existing
  test helper style)

**Interfaces:**
- Consumes: `polyorch_core::fs::{FsRoot, FileKind, StatInfo}`; existing
  `crate::tui::sanitize_terminal_text` (or keep sanitization in renderer if module is
  UI-free; preview returns raw lossy lines plus `binary/truncated` flags).
- Produces:
  - `pub(crate) const FILE_PREVIEW_LIMIT_BYTES: u64 = 262_144;`
  - `pub(crate) const FILE_ENTRY_LIMIT: usize = 2000;`
  - `pub(crate) struct FileTree` with
    `pub(crate) fn open(root: impl AsRef<std::path::Path>) -> Result<Self, String>`,
    `pub(crate) fn rows(&self) -> &[FileRow]`,
    `pub(crate) fn toggle(&mut self, rel: &str) -> Result<(), String>`,
    `pub(crate) fn set_expanded(&mut self, rel: &str, expanded: bool) -> Result<(), String>`,
    `pub(crate) fn refresh(&mut self) -> Result<(), String>`,
    `pub(crate) fn preview(&self, rel: &str) -> Result<FilePreview, String>`.
  - `pub(crate) struct FileRow { pub rel: String, pub label: String, pub kind:
    FileRowKind, pub depth: usize, pub expanded: bool }`;
    `pub(crate) enum FileRowKind { Dir, File, Symlink, Truncated, Error }`.
  - `pub(crate) struct FilePreview { pub rel: String, pub bytes: u64,
    pub lines: Vec<String>, pub binary: bool, pub truncated: bool }`.
  - `pub(crate) fn preview_rel_for_row(rows: &[FileRow], selected: usize) -> Option<&str>`
    (pure helper used by Main).

- [ ] **Step 1: Write failing model tests**

Add `file_tree_sorts_dirs_before_files_and_skips_state_dirs`,
`file_tree_never_follows_symlinks`, `file_tree_caps_directory_entries`,
`file_tree_refresh_preserves_existing_expansion`,
`file_preview_caps_oversized_before_read`, `file_preview_detects_binary_and_lossy_utf8`,
and `file_preview_rejects_escape_paths`. Assert root listing skips `.git`, `.polyorch`,
`.pixi`; dirs sort before files; symlink row is inert/classified and never read;
2001-entry dir yields 2000 entries plus `Truncated`; a file of `FILE_PREVIEW_LIMIT_BYTES
+ 1` returns `truncated = true` without reading content (use an unreadable-file or size
assertion); NUL-byte file returns `binary = true`; `../outside` and absolute paths error.

Run: `cargo test --locked -p polyorch-cli --lib tui_files -- --test-threads=1`
Expected: compile/test failure (missing module).

- [ ] **Step 2: Implement `tui_files.rs`**

Open root with `FsRoot::open`; load only root directory in `open`/`refresh`. Use
`FsRoot::read_dir` + `stat`, skip `HIDDEN_DIRS`, sort by `(kind != Dir, label)`, lazily
load expanded dirs on `toggle`/`set_expanded`. For preview: `stat` first; if
`size > FILE_PREVIEW_LIMIT_BYTES` return a single truncated marker result without
`read_file`; else `read_file`, detect NUL in first 8 KiB, decode lossy UTF-8 and split
lines while preserving line count; no writes. Keep preview content memory-only.

Run: `cargo test --locked -p polyorch-cli --lib tui_files -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_files.rs crates/polyorch-cli/src/main.rs && git commit -s -m "feat(tui): add read-only files model"`

---

### Task 3: Integrate App state, context-driven Main, and IDE rendering

**Files:**
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs`
- Test: unit tests in `tui_fullscreen.rs` (`TestBackend`/render helpers), no PTY yet

**Interfaces:**
- Consumes: `PaneId`, `LayoutAreas`, `FileTree`, `FilePreview`, existing
  `WorkspaceModel`, `DescribeInfo`, `LogBuffer`, `query_data`, `find_manifest`.
- Produces:
  - `enum MainView { Details, File(String) }` on `App`.
  - `App` fields from DESIGN: `files: Option<FileTree>`, `files_error: Option<String>`,
    `files_selection: Option<String>`, `files_scroll: usize`,
    `files_filter_query: String`, `files_filter_active: bool`, `main_view: MainView`,
    `main_scroll: usize`, `main_wrap: bool`, `last_navigator: PaneId`.
  - `fn build_file_tree(flags: &Flags) -> Result<FileTree, String>` using
    `find_manifest(flags.manifest.as_deref())` parent directory and `FsRoot`;
    failures set `files_error` and leave Workspace/Details/Logs usable.
  - `fn main_lines(app: &App, width: u16) -> Vec<String>` dispatch: Details uses
    existing `details_wrapped_lines`; File uses `FileTree::preview` + sanitize +
    display-width wrapping; empty/loading/error/binary/truncated markers.
  - `fn render_main(...)` and `fn render_files(...)` with titles
    `Workspace Outline`, `Files`, `Details: <selector>`/`File: <rel>`, `Logs (N lines)`;
    one scrollbar per overflowing pane; existing header/footer unchanged.

- [ ] **Step 1: Write failing render/state tests**

Add `ide_render_shows_workspace_files_main_logs_at_100x30`,
`ide_workspace_selection_shows_details_and_file_selection_switches_main`,
`ide_binary_and_oversized_previews_render_markers`,
`ide_refresh_reloads_files_and_preserves_expansion`,
`ide_layout_fallback_hides_files_without_panic`, and
`logs_viewport_and_details_scroll_follow_named_rects`. Use small temp workspaces;
assert titles appear in expected sizes, no content leaks into Logs, fallback renders
only three panes, and `1x1`/`40x10` draw safely.

Run: `cargo test --locked -p polyorch-cli --lib tui_fullscreen -- --test-threads=1`
Expected: failures for missing fields/rendering.

- [ ] **Step 2: Implement App state, lazy loading, rendering, refresh**

Initialize FileTree after Workspace preflight; if root/FsRoot open fails record
sanitized `files_error`. On Workspace node selection set `MainView::Details`; on Files
selection set `MainView::File(rel)` and load preview lazily (no caching required beyond
selection; avoid re-reading on every draw by cache `Option<(String, Result<FilePreview,
String>)>` if needed). Render four panes by `PaneId`; preserve existing footer status/
hints; use `log_viewport_h` from `Logs` inner rect and `main_scroll` for details/file
with clamp; `w` in Main toggles wrap later Task 4 (state field available now).
Refresh reloads workspace as today, reloads FileTree preserving expanded paths, clears
preview cache, leaves old state on failure.

Run: `cargo test --locked -p polyorch-cli --lib tui_fullscreen -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_fullscreen.rs && git commit -s -m "feat(tui): render IDE layout and file preview"`

---

### Task 4: Complete focus, keyboard, filter, mouse, footer, and palette behavior

**Files:**
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs`
- Test: unit tests in `tui_fullscreen.rs`

**Interfaces:**
- Consumes: `PaneId` geometry, `ACTIONS` registry, existing filter/mouse/scrollbar/palette
  handling.
- Produces: new registry actions `files.open` (Enter: toggle dir or focus Main for file),
  `main.toggle_wrap` (`w`), `Focus` behavior for four panes, per-navigator filter state,
  hit testing keyed by named pane rects.

- [ ] **Step 1: Write failing interaction tests**

Add `files_enter_right_left_expand_open_and_focus_main`,
`main_escape_returns_to_last_navigator_before_clearing_status`,
`files_filter_matches_loaded_relative_paths_and_esc_clears_only_files`,
`ide_mouse_click_wheel_and_scrollbar_drag_use_named_panes`,
`ide_footer_hints_and_actions_are_focus_aware`, and
`execution_keys_use_workspace_selection_from_files_and_main`. Assert Tab/BackTab order
in Ide vs fallback, Files Enter/Right/Left, Main `w` wrap, Esc precedence (modal ->
filter -> Main back -> status), Footer hint labels for Files/Main, palette ordering
`files.open`/`main.toggle_wrap` first, mouse click focus + wheel scroll without focus
change + scrollbar drag columns, and `b/t/p/r` still target Workspace selection from
Files focus.

Run: `cargo test --locked -p polyorch-cli --lib tui_fullscreen -- --test-threads=1`
Expected: failures for missing dispatch/hit/hints.

- [ ] **Step 2: Implement input/filter/mouse/action integration**

Replace index-based focus cycling with `PaneId::cycle_visible(mode, forward)`; route
Up/Down/PgUp/PgDn/Home/End/Enter/Right/Left by `PaneId`. Files keys: move selection,
expand/collapse dirs, Enter focuses Main for files; Main keys scroll + `w` wrap; Esc
precedence as above; Logs unchanged. `/` targets Files when Files focused, Workspace
otherwise (preserve existing Main/Logs compatibility); store filter query/active per
navigator and clear only the target on Esc. Mouse hit tests iterate named pane rects
(skip zero rects), wheel scrolls hovered pane, scrollbar drag/track click uses its
pane; cancel drag on layout/refresh. Add `files.open`/`main.toggle_wrap` to `ACTIONS`
with enable/dispatch rules; update footer token plan (keep required tokens/compact fit
and clickable hits) and palette ordering.

Run: `cargo test --locked -p polyorch-cli --lib tui_fullscreen -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

`git add crates/polyorch-cli/src/tui_fullscreen.rs && git commit -s -m "feat(tui): add IDE pane navigation and mouse"`

---

### Task 5: Documentation, PTY coverage, evidence, and full verification

**Files:**
- Modify: `crates/polyorch-cli/tests/tui_exec.rs`
- Modify: `docs/derived/cli.md`, `docs/tutorials.md`, `docs/derived/outline.md`,
  `docs/plans/README.md`
- Create: `docs/governance/tui-ide-layout-evidence.md`
- Test: `tui_exec.rs`, `tui_view` doc-contract test, full workspace suites

**Interfaces:**
- Consumes: implemented Task 1-4 behavior and existing PTY harness
  `spawn_tui`/screen parser.
- Produces: updated TUI contract documentation/help markers and evidence with
  single-defect negative proofs.

- [ ] **Step 1: Add PTY and doc-contract failing tests**

Add PTY `tty_fullscreen_ide_layout_navigation_preview_and_mouse` (100x30 start, assert
titles/rect geometry tokens, select Workspace and Files, preview file, Tab cycle,
mouse focus + scrollbar, exit 0), update hardcoded wide coordinates in existing PTY
tests, and update `tui_view` doc marker assertions for: left sidebar Workspace above
Files, Main Details/File text, bottom Logs, `Ide` threshold, read-only file preview,
`Esc` back, and no edit/save/plugin claims. Add negative-proof fixtures/tests for:
failure to hide Files in fallback, preview symlink/limit/binary handling, missing
filter target restore, and stale footer hint. Run targeted tests and observe red for the
new/mismatched contracts before implementation finalization.

Run: `cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1` and
`cargo test --locked -p polyorch-cli --lib tui_view -- --test-threads=1`
Expected: red until implementation/docs are complete.

- [ ] **Step 2: Update docs, help, and evidence**

Update `docs/derived/cli.md` TUI section with exact layout/key/footer/filter/file-preview
contract; update `docs/tutorials.md` TUI note; update `docs/derived/outline.md` TUI
status line; add plan row to `docs/plans/README.md`; write
`docs/governance/tui-ide-layout-evidence.md` recording:
- PTY/unit names and outputs; exact commands;
- planted single-defect negative proofs (observe red, revert, green) for layout branch,
  Files visibility fallback, symlink/oversize/binary preview, focus restore, mouse
  hit rect, filter scope, footer/palette context;
- no Claude/agent-only tooling dependency, no new crate, no `--plain` regression.

Run: `cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1`,
`cargo test --locked -p polyorch-cli --lib tui_view -- --test-threads=1`.
Expected: PASS.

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

Expected: all PASS; no new `#[ignore]`; budgets `status.md < 8000 B`, `AGENTS.md <=
16384 B`; evidence updated.

Commit:

`git add crates/polyorch-cli/tests/tui_exec.rs docs/derived/cli.md docs/tutorials.md docs/derived/outline.md docs/plans/README.md docs/governance/tui-ide-layout-evidence.md && git commit -s -m "test(tui): cover IDE layout and file preview"`

## Acceptance Matrix

| ID | Requirement | Evidence | Task |
| :--- | :--- | :--- | :--- |
| I1 | Wide IDE 100x30 geometry and breakpoints; Files hidden in fallback | `ide_layout_geometry_at_100x30`, `ide_layout_boundary_requires_100x23_or_higher`, `ide_layout_hides_files_in_compact_stacked_single`, `focus_cycle_uses_only_visible_panes`, existing `layout_responsive_boundaries` | 1 |
| I2 | Read-only lazy Files tree confined by FsRoot; symlink/limit/binary/escape handling | `file_tree_*`, `file_preview_*` unit tests | 2 |
| I3 | Four-pane rendering; context-driven Details/File Main; refresh/fallback/tiny safety | `ide_render_*`, `ide_workspace_selection_*`, `ide_refresh_*`, `logs_viewport_*`, `draw_renders_shell_*` | 3 |
| I4 | Focus cycles, Files/Main keys, Esc precedence, per-navigator filter, mouse/scrollbar, footer/palette | Task 4 unit tests | 4 |
| I5 | PTY behavior, docs/help truthfulness, negative proofs, full gates, no new deps/ignores | `tty_fullscreen_ide_layout_navigation_preview_and_mouse`, `tui_view`, `docs/governance/tui-ide-layout-evidence.md`, full gate commands | 5 |

## Self-Review

- **Spec coverage:** DESIGN §Proposed Architecture maps to Tasks 1-4; security and
  fallback constraints map to Tasks 2, 3, 5; open adjudications remain listed in DESIGN
  and block implementation until ruled.
- **Step scan:** every step names one test/command or one implementation surface; no
  unowned "handle edge cases" placeholders.
- **Type consistency:** `PaneId`/`LayoutMode`/`LayoutAreas` names match DESIGN and all
  later tasks; `FileTree`/`FilePreview`/`MainView` fields are defined before use.
- **Review Focus:** each of the five failure classes names a test in Tasks 1-5.
- **Proportion:** plan specifies interfaces, tests, and boundaries; implementation
  bodies remain for the executor.
