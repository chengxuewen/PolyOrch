# TUI IDE Layout Design

> **Status: adjudicated, 2026-12-23; implementation not started.** The user walked
> the layout adjudications one by one (8/8 rulings below). D80/D81/D82 remain the
> binding implemented TUI contract until this design is approved for execution.

## Adjudication Summary (user-adjudicated one by one, 2026-12-23)

| # | Decision | Ruling | Key note |
|---|---|---|---|
| 1 | Left sidebar lower pane | **A** | `Workspace` on top, `Files` below; Details stays in Main (no duplicate). |
| 2 | Details vs file text in Main | **A** | One context-driven Main reading board: Workspace node -> `Details`; Files selection -> file preview; no tabs. |
| 3 | Logs placement | **A** | Logs under Main only, sidebar full height (VS Code default Center alignment). |
| 4 | Files scope + safety | **A + additions** | Read-only workspace tree by default; optional `Show all` toggle and optional `Edit` toggle (see 4a). |
| 4a | Editable scope (supplement) | **B** | Built-in basic text editor plus complete file management (new file/folder, rename, delete with confirmation); no external `$EDITOR`; basic undo/redo included; no copy/move/paste. |
| 5 | Keymap additions | **A** | Contextual keys, no digit pane jumps, Action Palette/footer mirrors every new action; panel collapse/maximize later added by 6a. |
| 6 | Breakpoint and ratios | **A** | Ide at `w >= 100 && body_h >= 18`; width `30/70` (clamped sidebar 28-48), sidebar `55/45`, right `60/40`; fallbacks hide Files. |
| 6a | Collapse/expand (supplement) | **B** | `Ctrl-B` toggle sidebar, `Ctrl-J` toggle logs, `+` maximize focused pane, `_` restore normal Ide layout; toggles only in Ide; no drag resize, no persistence. |

No adjudication was skipped. Implementations below assume these rulings; the plan was
updated to include file operations, edit session, collapse/maximize, and their negative
proofs. Implementation requires explicit user approval.

## Goal and Boundary

Turn the full-screen TUI into a fixed, semantic IDE-like workbench:

- **Left sidebar:** `Workspace` outline (top) and `Files` tree (bottom); full body height.
- **Center Main:** single context-driven read-only/editable text area (`Details` for a
  Workspace node, file preview/edit for a Files entry), scrollable/wrappable.
- **Bottom Logs:** existing event stream under Main (right region only), with existing
  follow/wrap/scroll/cancel behavior.
- **Optional layout controls:** hide/show sidebar and logs; maximize/restore the focused
  pane; show-all files; explicit edit mode. Layout state is in memory only (no config or
  persistence).
- **Header/footer:** preserve existing counts/status/footer hints; footer becomes
  focus-aware for the four panes and mirrors clickable actions through the Action Palette.

PolyOrch is an orchestration workbench, not a general editor. Non-goals: copy/move/paste
file operations, trash/delete undo, multi-file tabs/splits, syntax highlighting,
formatters/search-replace, external `$EDITOR`, LSP/debugger/DAP, plugins/dock/drag-resize,
persisted layout profiles, and visual themes. `--plain`/non-TTY/disabled line mode and
all query/execution contracts remain unchanged.

## Current State (in-repo first-hand)

- `crates/polyorch-cli/src/tui_fullscreen.rs:1549-1706` defines `LayoutMode::{Wide,
  Compact, Stacked, Single}`, `LayoutAreas { header, body, footer_status, footer_hints,
  panes: [Rect; 3], inner: [Rect; 3], mode }`, and `layout_areas(area, focus)`.
- `crates/polyorch-cli/src/tui_fullscreen.rs:2072-2076` has `Focus::{Targets, Details,
  Logs}`; `App` (`:2365-2480`) stores workspace selection/details cache,
  `detail_scroll`, `LogBuffer`, mouse drag, and action/footer state.
- Workspace data loads through `query_data("list"|"graph"|"doctor"|"describe")`
  (`:3520-3530`); TUI execution uses the existing CLI engine; `--plain` and non-TTY
  paths are separate.
- `crates/polyorch-core/src/fs.rs:134-432` provides fd-relative `FsRoot` with `stat`,
  `read_dir`, `read_file`, `write_file_with_mode`, `mkdir`, `remove`,
  `remove_dir_all`, `rename`; reuse it for all Files reads and writes (no new dependency,
  no symlink escape).
- Existing responsive/PTY tests pin 100x30 coordinates (e.g.
  `crates/polyorch-cli/tests/tui_exec.rs:2400`, `:2504`) and layout boundaries.

## Community and Mainstream Practice

Evidence-caliber legend: **in-repo** = verified source in this repository;
**live-web-full** = official docs/repo file fetched 2026-12-23 and read;
**live-web-snippet** = search result snippet only; **model** = model knowledge (not used
for claims below).

| Project | Observed practice | Evidence caliber | What PolyOrch borrows / rejects |
| :--- | :--- | :--- | :--- |
| VS Code | Six workbench areas: Activity Bar, Primary/Secondary Side Bar, Editor, Panel below editor, Status Bar; Panel default alignment Center spans editor width only; layout density Compact; Maximize Panel command/chevron; Explorer creates/deletes/renames files; editing uses explicit save, unsaved badge, hot-exit backup. | live-web-full: `https://code.visualstudio.com/docs/getting-started/userinterface`, `https://code.visualstudio.com/docs/configure/custom-layout`, `https://code.visualstudio.com/docs/editor/codebasics`; live-web-snippet: `https://code.visualstudio.com/docs/reference/default-keybindings` (checked 2026-12-23) | Borrow sidebar-over-panel geometry, Panel Center default, focus-aware hide/show, explicit save/unsaved guard, standard create/delete/rename. Reject movable/persisted layout and plugin surfaces. |
| VS Code extension UX guidelines | Panel is for supporting functionality benefiting from horizontal space; do not put always-visible content there because users minimize it. | live-web-full: `https://code.visualstudio.com/api/ux-guidelines/panel` (checked 2026-12-23) | Logs belong in the bottom panel; Workspace/Files stay visible in the sidebar; Main remains primary. |
| JetBrains IDEs | Tool windows surround the editor, have show/hide shortcuts, hide-all/restore-all (`Ctrl+Shift+F12`), view tabs/dropdowns; Project tool window creates/opens items. | live-web-full: `https://www.jetbrains.com/help/idea/tool-windows.html` (checked 2026-12-23); live-web-snippet: Project tool window docs | Borrow focus-return and hide/restore; keep fixed four semantic panes, no movable dock framework. |
| lazygit | Side panels left drive one main view right; `Tab`/`Shift-Tab` cycle, digits jump, `+`/`_` cycle normal/half/fullscreen; default side panel width ~0.3333; external editor via `e` (lazygit uses an external editor; PolyOrch chose an internal minimal editor by ruling 4a). | live-web-full: `https://raw.githubusercontent.com/jesseduffield/lazygit/master/docs/Config.md` and `pkg/config/user_config.go`; live-web-snippet: `https://lazygit.dev/docs/guide/`, `https://lazygit.dev/keybindings` (checked 2026-12-23) | Borrow selection-driven Main, ~1/3 sidebar, maximize screen mode; reject digit jumps (ruling 5) and external editor (ruling 4a). |
| k9s | Primary table plus YAML/logs/details views; `f` toggles fullscreen for Log/YAML/Details; logs configurable history/wrap/autoscroll. | live-web-full: `https://raw.githubusercontent.com/derailed/k9s/master/README.md` (checked 2026-12-23) | Borrow fullscreen-able detail/log views; keep PolyOrch log bounds/follow/wrap already implemented. |
| Neovim / Vim | Windows/buffers/tabs; quickfix error window defaults ~10 lines and can close; `:w` writes whole buffer; external file-change warnings before overwrite; `:checktime` checks timestamps/content. | live-web-full: `https://neovim.io/doc/user/windows/`, `https://neovim.io/doc/user/quickfix/`; live-web-snippet: `https://neovim.io/doc/user/editing` and GitHub runtime docs (checked 2026-12-23) | Borrow explicit save and save-time conflict check; reject modal editing outside explicit Edit mode. |
| btop | Fixed layout presets (preset 0 all boxes; max 9) and tree/detail views. | live-web-full: `https://raw.githubusercontent.com/aristocratos/btop/main/README.md` (checked 2026-12-23) | Borrow small deterministic presets/responsive modes, not a layout editor. |
| Atom | GitHub announced retirement 2022-06-08 and archived Atom 2022-12-15; package management stopped and no security updates followed. | live-web-full: `https://github.blog/news-insights/product-news/sunsetting-atom/` (checked 2026-12-23) | Cautionary: do not build a plugin/dock/customization platform around the workbench; keep fixed opinionated panes. |

## Three Lenses

### 1. Community / mainstream practice

Desktop IDEs converge on navigator-left, primary content-center, output-bottom, with
explicit hide/maximize commands and standard file management in the explorer. Terminal
tools simplify further: few panes, strong focus, context-driven main view, preset screen
modes. Vim/Neovim provide primitives and explicit save/conflict checks; lazygit validates
context-driven main and screen modes but delegates editing; Atom is a cautionary example
of customization/extension weight. PolyOrch takes: fixed IDE shell, context-driven
Main, standard file operations plus a bounded built-in editor, explicit save/conflict
handling, and small preset layout toggles; it rejects dock/plugin/tab/modal-editor scope.

### 2. Long-term account (v1 / v2 / v3+)

- **v1 (this design):** fixed four semantic panes; layout visibility/maximize in memory;
  Files lazy tree via `FsRoot` with `Show all` toggle; explicit `Edit` mode with bounded
  text editing, basic undo/redo, new file/folder, rename, confirmed delete, atomic save
  with conflict detection and unsaved-change guard. Locks in: `FsRoot`-only writes,
  named panes, layout pure geometry, `MainView`/`EditSession` boundaries. Reversible:
  layout state is in memory; edit/write path isolated; default read-only/off.
- **v2 (if real use asks):** copy/move/paste, trash or delete undo, larger preview/edit
  window with streaming, jump history, syntax highlighting, multi-file tabs, panel
  resize. Additive over v1 boundaries; no rewrite of engine/query contracts.
- **v3+ (not planned):** external editor delegation, plugin views, full code editor
  features. Each needs a new ruling and security model; fixed shell leaves room but does
  not pre-build them.
- **Growth:** last-used layout/state is not persisted; very large repos rely on lazy
  directory loads, 2000-entry cap, 256 KiB preview/edit cap, 64-step/1 MiB undo cap;
  hidden state dirs stay behind `Show all`; writes are user-initiated only and never
  silent.

### 3. Most reasonable option (stand)

**Fixed semantic IDE shell + context-driven Main + built-in basic file management/editor**
(rulings 1-6a). It delivers the complete IDE workbench the user asked for with bounded,
reviewable write semantics, standard VS Code-like collapse/maximize controls, and no
dock/persistence/editor-platform complexity.

## Region Geometry and Layout State

Header/footer rows keep D81 formulas. `LayoutMode` becomes:

- **Ide** when `w >= 100 && body_h >= 18` (minimum terminal 100x23):
  - `sidebar_w = ((w as u32 * 30) / 100).clamp(28, 48) as u16`, `main_w = w - sidebar_w`.
  - `workspace_h = (body_h as u32 * 55 / 100) as u16`, `files_h = body_h - workspace_h`.
  - `main_h = (body_h as u32 * 60 / 100) as u16`, `logs_h = body_h - main_h`.
  - Normal state at 100x30: sidebar 30 cols; Workspace outer 30x13/inner 28x11; Files
    30x12/inner 28x10; Main 70x15/inner 68x13; Logs 70x10/inner 68x8.
  - Layout state: `PanelState { sidebar_visible: bool, logs_visible: bool, maximized:
    Option<PaneId> }`, defaults `true, true, None`. All state is memory-only.
  - `Ctrl-B` toggles `sidebar_visible`: hidden -> Main/Logs span full body width; focus
    on Workspace/Files falls back to Main; reopening restores last sidebar focus.
  - `Ctrl-J` toggles `logs_visible`: hidden -> Main fills right region height, sidebar
    split uses full body height; focus on Logs falls back to Main; reopening restores
    Logs focus. Both hidden -> Main fills entire body.
  - `+` sets `maximized = Some(focus)` (visible pane fills body; hides others), `_` or
    pressing `+` again clears maximized; collapse flags are preserved. Hidden pane is
    never maximized; focus always moves to a visible pane. Toggles apply only in Ide;
    resizing to fallback modes ignores these flags (state retained for next Ide resize).
- **Compact** (`w >= 64 && body_h >= 5`, not Ide): columns Workspace/Main/Logs
  `28/30/42`; Files hidden/Rect::ZERO.
- **Stacked** (`w < 64 && body_h >= 9`): vertical rows Workspace/Main/Logs `30/30/40`;
  Files hidden.
- **Single** otherwise: focused visible pane fills body; Files visible only in Ide.
- `w == 0 || h == 0`: no layout/draw.

## Modules and Interfaces

- Create `crates/polyorch-cli/src/tui_layout.rs`:
  - `pub(crate) enum PaneId { Workspace, Files, Main, Logs }` with `index()`,
    `is_visible(LayoutMode, PanelState)`, `cycle_visible(LayoutMode, PanelState,
    forward)`.
  - `pub(crate) struct PanelState { pub sidebar_visible: bool, pub logs_visible: bool,
    pub maximized: Option<PaneId> }` (`Default = true/true/None`).
  - `pub(crate) enum LayoutMode { Ide, Compact, Stacked, Single }`.
  - `pub(crate) struct LayoutAreas { header, body, footer_status, footer_hints,
    panes: [Rect; 4], inner: [Rect; 4], mode }` with `pane(id)`, `inner_pane(id)`.
  - `pub(crate) fn layout_areas(area: Rect, focus: PaneId, state: PanelState) ->
    Option<LayoutAreas>`; `pane_inner(outer)`.
- Create `crates/polyorch-cli/src/tui_files.rs`:
  - `FILE_PREVIEW_LIMIT_BYTES = 262_144`, `FILE_ENTRY_LIMIT = 2000`,
    `EDIT_LIMIT_BYTES = 262_144`, `UNDO_STEP_LIMIT = 64`, `UNDO_BYTE_LIMIT = 1_048_576`.
  - `FileTree { root: FsRoot, expanded: HashSet<String>, show_all: bool, rows:
    Vec<FileRow>, error: Option<String> }`: `open(root)`, `rows()`, `toggle(rel)`,
    `set_expanded`, `refresh()`, `set_show_all(bool)`, `preview(rel)`, and mutation
    operations `create_file(parent_dir, name) -> Result<String, String>`,
    `create_dir(parent_dir, name) -> Result<String, String>`,
    `rename(rel, new_name) -> Result<String, String>`, `delete(rel) -> Result<(), String>`.
  - `FileRow { rel, label, kind: Dir|File|Symlink|Truncated|Error, depth, expanded }`,
    `FilePreview { rel, bytes, lines, binary, truncated }`.
  - All reads/writes go through `FsRoot`; `show_all=false` skips `.git`, `.polyorch`,
    `.pixi` (and show_all=true shows them); symlinks always inert/not followed; create
    name must be a single non-empty component without `/`, `\`, NUL, control chars, `.`
    or `..`; no overwrite on create/rename; delete handles file or recursive dir via
    FsRoot; entry cap/symlink/no-follow apply in both modes.
- Create `crates/polyorch-cli/src/tui_edit.rs`:
  - `EditSession { rel: String, original_bytes: Vec<u8>, lines: Vec<String>,
    cursor_row: usize, cursor_col: usize, dirty: bool, undo: Vec<Vec<String>>,
    redo: Vec<Vec<String>> }`.
  - Methods: `open(root: &FsRoot, rel: &str) -> Result<Self, String>` (rejects binary/
    >EDIT_LIMIT_BYTES; empty new file allowed); `insert_char(char)`,
    `insert_newline()`, `backspace()`, `delete_forward()`, `move_left/right/up/down()`,
    `home()`, `end()`, `page_up/page_down(viewport)`, `undo() -> bool`,
    `redo() -> bool`, `text() -> String`, `save(root: &FsRoot) -> Result<(), String>`.
  - Save: re-read current file through FsRoot and compare bytes with `original_bytes`
    (new-file deletion/change counts as conflict); if changed return conflict error
    without writing; otherwise preserve mode via `stat` and call
    `write_file_with_mode(rel, text.as_bytes(), mode, true)`; update original bytes and
    clear `dirty`. Undo/redo snapshots capped by 64 steps or 1 MiB retained.
- Extend `App` in `tui_fullscreen.rs`:
  - Fields: `panel: PanelState`, `show_all: bool`, `files: Option<FileTree>`,
    `files_error: Option<String>`, `files_selection: Option<String>`, `files_scroll`,
    `files_filter_query`, `files_filter_active`, `main_view: MainView` (`Details |
    File(String)`), `main_scroll`, `main_wrap`, `edit: Option<EditSession>`,
    `last_navigator: PaneId`, plus modal state for text prompts/file confirm/unsaved
    chooser. `workspace_selection` remains existing `selection`.
  - Startup builds FileTree from `find_manifest(flags.manifest.as_deref())` parent via
    `FsRoot::open`; failure shows inert Files error and leaves other panes usable.
  - Workspace node selection sets `MainView::Details`; Files selection sets
    `MainView::File(rel)` and previews lazily; `e` opens `EditSession` for selected
    editable file; new file creates empty file through FileTree then opens editor.
  - Main rendering: Details existing; File preview with binary/truncated markers; Edit
    draws lines with visible cursor and title `EDIT <rel>` plus `*` when dirty;
    edit/write content is memory-only and never appended to Logs/events/provenance;
    all rendered text passes sanitize.
  - Unsaved guard on: Esc exiting edit, changing file/workspace selection, refresh,
    rename/delete of edited file, starting execution (`b/t/p/r/c`), `q` quit; modal
    choices Save (`s`)/Discard (`d`)/Cancel (`Esc`). Delete confirmation requires
    explicit confirm (`y` or Enter on Confirm; `n`/Esc cancels); recursive directory
    delete shows a second warning in the same confirm text.
  - Refresh reloads Workspace, FileTree (preserve still-existing expanded dirs and
    selection), clears preview cache; on failure keep old state; if edited file exists
    unchanged keep edit state, if conflict show status and keep buffer.

## Keymap (final, from rulings 5 and 6a)

- **Global Normal:** `Tab`/`BackTab` cycle visible panes; `Ctrl-B` toggle sidebar;
  `Ctrl-J` toggle logs; `+` maximize focused pane; `_` restore normal Ide; `?` help;
  `:`/`Ctrl-P` Action Palette; `/` filter focused navigator; `F5`/`Ctrl-R` refresh;
  `q` quit; `b/t/p/r/c` and `x` unchanged (act on Workspace selection); no digit pane
  jumps.
- **Workspace:** existing selection/expand/reference/filter keys unchanged.
- **Files:** `j/k/Up/Down`, `Enter/Space/Right/Left` expand/open, `n` new file, `N` new
  folder, `F2` rename, `Delete` delete, `e` edit selected file, `a` toggle Show all;
  `/` filters loaded relative paths; prompt keys `Enter` confirm/`Esc` cancel.
- **Main:** `j/k/Up/Down/PgUp/PgDn/Home/End` scroll, `w` toggle wrap, `e` edit current
  file preview, `Esc` returns to last navigator (precedence: modal/filter -> Main back
  -> clear status).
- **Edit mode:** printable chars insert; `Enter` newline; `Backspace/Delete`; arrows/
  `Home/End/PgUp/PgDn`; `Tab` inserts two spaces; `Ctrl-S` save; `Ctrl-Z` undo; `Ctrl-Y`
  redo; `Esc` exits with unsaved guard; action/execution keys are text while editing.
  `Ctrl-Z` outside Edit still suspends the UI as before.
- **Action Palette/footer:** new actions (`files.open`, `files.new_file`,
  `files.new_folder`, `files.rename`, `files.delete`, `files.edit`,
  `files.toggle_show_all`, `view.toggle_sidebar`, `view.toggle_logs`,
  `view.toggle_maximize`, `main.toggle_wrap`, `edit.save`, `edit.undo`, `edit.redo`) are
  reachable from palette and footer hints where space permits; mouse clicks mirror
  keyboard; `--no-mouse` parity preserved. Maximum/deletion/unsaved dialogs are modal and
  swallow underlying clicks.

## Security and Data Boundary

- All file reads and writes use existing `FsRoot` (fd-relative, no-follow); no new crate,
  no arbitrary path input, no glob recursion, no external process/editor. `FsRoot::open`
  failure leaves Workspace/Details/Logs usable and Files inert.
- Show-all only changes listing visibility; symlinks stay inert; directory entries cap
  2000 with `Truncated`; preview/edit cap 262144 bytes before read; binary detection NUL
  in first 8 KiB; rendered lines sanitize terminal controls and bidi/format characters.
- Preview/edit contents stay in memory; never appended to Logs/events/provenance/status;
  file operations never run in read-only default state; edit mode requires explicit `e`;
  saving never silently overwrites an externally changed file; rename/create never
  overwrite existing paths; delete requires confirmation and has no undo/trash.
- Layout and toggles are in memory only (no config/lock/local-state schema changes);
  `--plain`/non-TTY paths unchanged; TUI still launches only current `polyorch`.

## Risks and Mitigations

- **Cramped 100x30:** exact geometry plus collapse/maximize; fallback below 100 cols or
  body < 18; tests at 100x30, 100x23, 120x40, 99x30, 80x24, 60x18, 40x10, 1x1.
- **Write safety:** FsRoot-only writes, atomic write preserving mode, conflict compare
  before save, default read-only, confirmed delete/no overwrite, negative proofs for
  read-only writes, symlink escape, oversized/binary edit rejection, conflict save,
  unsaved prompts, undo cap.
- **Layout state bugs:** pure layout/panel-state helpers; focus fallback tests for
  hidden/maximized panes and resize back/forth; mouse/scrollbar zero-rect skips; PTY
  coordinates updated from named rects.
- **Scope:** no copy/move, trash, tabs, syntax highlight, external editor, persisted
  layout; those require future rulings.

## Deferred / Future Rulings

- Copy/move/paste and multi-file operations; trash/recycle bin or delete undo.
- Syntax highlighting, formatting, search/replace, multi-file tabs/splits.
- External `$EDITOR` handoff; digit pane jumps; drag-resize/persisted layout profiles.
- Any TUI write path outside existing files (e.g., creating binary assets/templates).

## Sources

- Repo: `crates/polyorch-cli/src/tui_fullscreen.rs:1549-1706` (layout modes/geometry),
  `:2072-2076` (`Focus`), `:2365-2480` (`App` state), `:3520-3530` (query loading);
  `crates/polyorch-core/src/fs.rs:134-432` (`FsRoot` confinement and fs operations);
  `crates/polyorch-cli/src/main.rs:194` (`find_manifest`); `docs/derived/cli.md:213`
  (TUI launches only current `polyorch`); `docs/plans/tui-ide-layout/PLAN.md`.
- VS Code: `https://code.visualstudio.com/docs/getting-started/userinterface`,
  `https://code.visualstudio.com/docs/configure/custom-layout`,
  `https://code.visualstudio.com/docs/editor/codebasics`,
  `https://code.visualstudio.com/api/ux-guidelines/panel`,
  `https://code.visualstudio.com/docs/reference/default-keybindings` (checked
  2026-12-23; full pages except default-keybindings snippet).
- JetBrains: `https://www.jetbrains.com/help/idea/tool-windows.html`,
  Project tool window docs `https://www.jetbrains.com/help/idea/project-tool-window.html`
  (checked 2026-12-23; full page/snippet).
- lazygit: `https://raw.githubusercontent.com/jesseduffield/lazygit/master/docs/Config.md`,
  `https://github.com/jesseduffield/lazygit/blob/master/pkg/config/user_config.go`,
  `https://lazygit.dev/docs/guide/`, `https://lazygit.dev/keybindings` (checked
  2026-12-23; full raw files + search snippets for rendered docs).
- k9s: `https://raw.githubusercontent.com/derailed/k9s/master/README.md` (checked
  2026-12-23, full raw file).
- Neovim/Vim: `https://neovim.io/doc/user/windows/`,
  `https://neovim.io/doc/user/quickfix/`, `https://neovim.io/doc/user/editing`
  (checked 2026-12-23; full pages/snippet).
- btop: `https://raw.githubusercontent.com/aristocratos/btop/main/README.md` (checked
  2026-12-23, full raw file).
- Atom sunset: `https://github.blog/news-insights/product-news/sunsetting-atom/`
  (checked 2026-12-23, official GitHub Blog full page).
