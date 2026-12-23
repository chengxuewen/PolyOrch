# TUI IDE Layout Design

> **Status: draft, 2026-12-23.** Analysis and proposed architecture for the next TUI
> layout upgrade. Not implemented and not user-adjudicated yet; D80/D81/D82 remain the
> binding implemented TUI contract until this design is ruled and executed.

## Goal and Boundary

Turn the current three-pane full-screen TUI into a fixed, semantic IDE-like workbench:

- **Left navigation sidebar:** `Workspace` outline on top; `Files` tree below.
- **Center main area:** read-only text display for the selected context (node Details or
  a selected file preview), with a scrollbar and wrap/scroll controls.
- **Bottom panel:** existing `Logs` event stream under the main area (not under the
  sidebar), with follow/wrap/scroll/cancel behavior preserved.
- **Header and footer:** existing status/counts/context action hints remain; footer hints
  become focus-aware for the new panes.

PolyOrch is an orchestration workbench, not an editor. The layout borrows IDE spatial
grammar, not an editor feature set. Non-goals: text editing, saving, syntax-aware
editing, LSP/debugger/DAP, arbitrary shell, plugins/extensions, movable/dockable panels,
drag-resizable dividers, persisted layout profiles, tabs/multiple open editors, and
filesystem writes from the TUI. `--plain`/non-TTY/disabled line mode stays unchanged.

## Current State (in-repo first-hand)

- `crates/polyorch-cli/src/tui_fullscreen.rs:1549-1706` defines `LayoutMode::{Wide,
  Compact, Stacked, Single}`, `LayoutAreas { header, body, footer_status, footer_hints,
  panes: [Rect; 3], inner: [Rect; 3], mode }`, and `layout_areas(area, focus)`.
  Wide is `w >= 96 && body_h >= 6` with columns `Workspace 24% / Details 33% / Logs 43%`;
  Compact is `w >= 64 && body_h >= 5`; Stacked is `w < 64 && body_h >= 9`; otherwise
  Single.
- `crates/polyorch-cli/src/tui_fullscreen.rs:2072-2076` has `Focus::{Targets, Details,
  Logs}`; `App` stores workspace selection/details cache, `detail_scroll`, `LogBuffer`,
  mouse scroll drag, and action/footer state (`:2365-2480`).
- Workspace data is loaded through `query_data("list"|"graph"|"doctor"|"describe")`
  (`:3520-3530`); the TUI is a thin frontend and never writes workspace state.
- `crates/polyorch-core/src/fs.rs:134-432` already provides fd-relative `FsRoot` with
  `stat`, `read_dir`, `read_file` (no-follow confinement); this is the existing safe
  read surface for a Files pane (reuse-first, no new dependency).
- Existing responsive/PTY tests pin 100x30 coordinates (e.g.
  `crates/polyorch-cli/tests/tui_exec.rs:2400`, `:2504`) and layout unit tests pin
  `Wide/Compact/Stacked/Single` boundaries.

## Community and Mainstream Practice

Evidence-caliber legend: **in-repo** = verified source in this repository;
**live-web-full** = official project documentation fetched on 2026-12-23 and read;
**live-web-snippet** = search result snippet only; **model** = model knowledge, used
only where live evidence was not available (not used for claims below).

| Project | Observed practice | Evidence caliber | What PolyOrch should borrow / reject |
| :--- | :--- | :--- | :--- |
| VS Code | Workbench has six areas: Activity Bar, Primary Side Bar, Editor, Panel below the editor, Secondary Side Bar, Status Bar; Panel default alignment spans the editor area only and can be minimized/moved; views are rearrangeable; layout toggles/zen exist. | live-web-full: `https://code.visualstudio.com/docs/getting-started/userinterface`, `https://code.visualstudio.com/docs/configure/custom-layout` (checked 2026-12-23; Markdown/HTML full page) | Borrow sidebar-left + main-over-bottom-panel geometry and "panel spans main area only" default. Reject movable/dockable/persisted layout engine in v1; fixed semantic regions are enough. |
| VS Code extension UX guidelines | Panel is for supporting functionality that benefits from horizontal space; do not put always-visible content there because users minimize the Panel. | live-web-full: `https://code.visualstudio.com/api/ux-guidelines/panel` (checked 2026-12-23) | Logs are supporting output and may live in the bottom panel; Workspace and Files stay in the always-visible sidebar; Main remains primary and always visible on wide layouts. |
| JetBrains IDEs | Tool windows attach around the editor, have show/hide shortcuts, support "hide all tool windows" to focus the editor, and a tool window can hold several views via tabs/dropdown. | live-web-full: `https://www.jetbrains.com/help/idea/tool-windows.html` (checked 2026-12-23) | Borrow one primary content area and focus-return behavior; keep optional collapse/zoom as a future extension, not a drag/dock framework. |
| lazygit | Five side panels on the left select items; a main view on the right shows the selected item's context; `Tab` cycles panels, digits jump to panels, `Enter` drills into main, `Esc` returns; `+`/`_` cycle normal/half/fullscreen; `mainPanelSplitMode` defaults to flexible horizontal/vertical split and side panel width is configurable. | live-web-full: `https://raw.githubusercontent.com/jesseduffield/lazygit/master/docs/Config.md` (checked 2026-12-23); live-web-snippet: `https://lazygit.dev/docs/guide/` | Borrow selection-drives-main, focus cycle, and a single context-aware main view; keep fixed preset geometry instead of configurable split modes in this pass. |
| k9s | Primary resource table plus separate YAML/logs/details views; `f` toggles fullscreen for log/YAML/details views; logs have configurable line history, timestamps, wrap, autoscroll. | live-web-full: `https://raw.githubusercontent.com/derailed/k9s/master/README.md` (checked 2026-12-23) | Borrow fullscreen-able detail/log views as a future idea; do not copy permanent many-pane dashboards. Keep Logs bounded/scroll/follow already implemented in PolyOrch. |
| Neovim / Vim | Windows hold buffers and can split/tab; quickfix error window opens with configurable height (default ten lines) and can be closed; location lists are per-window. | live-web-full: `https://neovim.io/doc/user/windows/`, `https://neovim.io/doc/user/quickfix/` (checked 2026-12-23) | Borrow focusable panes and an optional bottom output/list window; reject modal editing semantics and arbitrary split commands. A PolyOrch workbench should stay discoverable without Vim muscle memory. |
| btop | Supports layout presets for boxes (preset 0 all boxes; max 9 presets) and tree/detail views. | live-web-full: `https://raw.githubusercontent.com/aristocratos/btop/main/README.md` (checked 2026-12-23) | Borrow the idea of a small fixed set of adaptive presets (our responsive modes), not a user-configurable layout editor. |
| Atom | GitHub announced retirement on 2022-06-08 and archived Atom on 2022-12-15; package management stopped working and no further security updates were provided. | live-web-full: `https://github.blog/news-insights/product-news/sunsetting-atom/` (checked 2026-12-23; official GitHub Blog) | Cautionary evidence against building a plugin/dock/customization platform around the workbench. Keep fixed opinionated panes and focus on orchestration value. |

## Three Lenses

### 1. Community / mainstream practice

The mainstream desktop IDEs (VS Code, JetBrains) converge on a small fixed grammar:
navigator on one side, primary content in the center, supporting output in a
collapsible/optional bottom panel. Terminal tools that age well (lazygit, k9s, btop)
simplify further: **fewer simultaneous panes, strong focus, context-driven main view,
and fullscreen/mode switching** instead of drag-and-drop docking. Vim/Neovim provide
powerful primitives but assume editor users and plugins; Atom is a cautionary example
of customization/extension weight outliving its product value. PolyOrch should take
the IDE grammar and the TUI discipline: fixed semantic zones, context-driven main
view, responsive fallbacks, no layout-editor framework.

### 2. Long-term account (v1 / v2 / v3+)

- **v1 (this design):** four named panes (`Workspace`, `Files`, `Main`, `Logs`) with
  deterministic geometry; `Main` is context-driven (`Details` for workspace selection,
  read-only file preview for Files selection); Files is lazy, read-only, confined via
  existing `FsRoot`; no persisted layout/config schema, no new dependency. Locks in:
  semantic pane names/rects, focus model, file preview safety rules. Reversible cost:
  layout helper and tests are isolated in one module; no data-contract change.
- **v2 (if real use asks):** keyboard collapse/zoom of sidebar/panel, navigation
  history/back-forward in Main, maybe sidebar tab switch `Files | Details` if users want
  two navigators; improve preview read cap beyond 256 KiB with streaming window. These
  are additive over the fixed pane IDs; no rewrite of workspace/query/execution layers.
- **v3+ (not planned here):** multiple preview tabs, syntax highlighting, editable
  files, plugin-contributed views. Each would need a new product ruling and security
  model; the fixed shell leaves room but does not pre-build them. Growth pressure
  (huge repos, many files, deep logs) is handled before v3 by lazy directory loading,
  per-dir entry caps, and lazy previews rather than a layout configurability platform.
- **Reversal analysis:** fixed panes are cheap to change (one pure geometry function
  and tests). A moveable/dockable layout or plugin surface would lock in state
  serialization, drag/drop, persistence, and test complexity immediately; it is the
  expensive option to reverse and is rejected for v1.

### 3. Most reasonable option (stand)

**Option A: fixed semantic three-zone IDE shell with context-driven Main, Files under
Workspace, and Logs under Main.** It is the smallest complete IDE layout that uses the
existing thin-frontend data flow and safe `FsRoot` reads. It keeps the familiar
left-navigate / center-read / bottom-output mental model, stays usable at 100x30, and
avoids the complexity and maintenance cost of dock managers, tabs, or modal editing.

## Options Considered

| Option | Shape | Pros | Cons | Verdict |
| :--- | :--- | :--- | :--- | :--- |
| A | Sidebar `Workspace` over `Files`; right `Main` over `Logs`; context-driven Main; read-only Files | Matches IDE grammar; selection immediately drives text/log; reusable FsRoot; no duplicate Details | Four areas at 100x30; sidebar panes and Logs shorter; Files adds read-security scope | **Recommended** |
| B | Sidebar `Workspace` over tabbed `Files/Details`; Main shows file text only | Keeps Details in sidebar; fewer Main modes | Duplicates Details if Main also shows it; tab state adds keys/tests; less clear what Main shows for a workspace node | Reject for v1; keep as future sidebar tab if needed |
| C | Dynamic dock manager: moveable/resizable panels, tabs, persisted layout, plugin views | Maximum flexibility, closest to VS Code/JetBrains | Huge state/test/mouse/config scope; conflicts with thin TUI and deferred keymap/customization; Atom-style overbuild | Reject |
| D | Only re-arrange existing Workspace/Details/Logs; no Files | Smallest change | Does not deliver "complete IDE" or filesystem navigation | Intermediate task inside A (Task 1/3), not final scope |

## Proposed Architecture

### Region geometry (deterministic, pure `tui_layout.rs`)

Header/footer rows keep the exact D81 formulas. Body layout modes become:

- `Ide` when `w >= 100 && body_h >= 18`:
  - `sidebar_w = ((w as u32 * 30) / 100).clamp(28, 48) as u16`, `main_w = w - sidebar_w`.
    At 100 columns: sidebar 30, main 70. At 160: sidebar 48 (capped), main 112.
  - Left sidebar: `workspace_h = (body_h as u32 * 55 / 100) as u16`,
    `files_h = body_h - workspace_h`. At body_h=25: 13/12; inner heights 11/10.
  - Right region: `main_h = (body_h as u32 * 60 / 100) as u16`,
    `logs_h = body_h - main_h`. At body_h=25: 15/10; inner heights 13/8.
  - Rects: `Workspace` top-left, `Files` bottom-left, `Main` top-right, `Logs`
    bottom-right (right of the sidebar, not full width). Main/logs share the right
    column width; sidebar is full body height.
- `Compact` (existing `w >= 64 && body_h >= 5`): three columns Workspace/Main/Logs
  (`28/30/42`); `Files` rect is zero/hidden.
- `Stacked` (`w < 64 && body_h >= 9`): three vertical rows Workspace/Main/Logs
  (`30/30/40`); `Files` rect is zero/hidden.
- `Single` otherwise: focused visible pane fills the body; `Files` is only visible in
  `Ide`; resizing hides it and moves focus to the nearest visible pane (Workspace/Main).
- `w == 0 || h == 0`: no layout/draw, existing safe behavior.

At 100x30: header 3, footer 2, body 25; sidebar 30 cols with inner 28, Workspace outer
13/inner 11 rows, Files outer 12/inner 10 rows; Main outer 15/inner 13 rows; Logs outer
10/inner 8 rows. Every pane can scroll; no attempt to fit all content simultaneously.

### Modules and interfaces

- Create `crates/polyorch-cli/src/tui_layout.rs` (or keep module private in CLI crate;
  no public API). Move layout enums/geometry here so rendering/input/tests share one
  source of truth:
  - `pub(crate) enum PaneId { Workspace, Files, Main, Logs }` with
    `index() -> usize`, `is_visible(LayoutMode) -> bool`,
    `cycle_visible(mode, forward) -> PaneId`.
  - `pub(crate) enum LayoutMode { Ide, Compact, Stacked, Single }`.
  - `pub(crate) struct LayoutAreas { header: Rect, body: Rect, footer_status:
    Option<Rect>, footer_hints: Option<Rect>, panes: [Rect; 4], inner: [Rect; 4],
    mode: LayoutMode }`.
  - `pub(crate) fn layout_areas(area: Rect, focus: PaneId) -> Option<LayoutAreas>`.
  - Existing `Focus` becomes `PaneId`; update references/tests systematically.
- Create `crates/polyorch-cli/src/tui_files.rs`:
  - `pub(crate) const FILE_PREVIEW_LIMIT_BYTES: u64 = 262_144;`
  - `pub(crate) const FILE_ENTRY_LIMIT: usize = 2000;`
  - `const HIDDEN_DIRS: [&str; 3] = [".git", ".polyorch", ".pixi"];`
  - `pub(crate) struct FileTree { root: FsRoot, expanded: HashSet<String>, rows:
    Vec<FileRow>, error: Option<String> }`; `open(root: impl AsRef<Path>)` loads root
    directory only; `rows()`, `toggle(rel)`, `refresh()` (preserve still-existing
    expanded dirs), `preview(rel)`.
  - `FileRow { rel: String, label: String, kind: FileRowKind, depth: usize, expanded:
    bool }`; `FileRowKind::{Dir, File, Symlink, Truncated, Error}`.
  - `FilePreview { rel: String, bytes: u64, lines: Vec<String>, binary: bool,
    truncated: bool }`.
  - `FileTree::preview` uses only `FsRoot::{stat, read_dir, read_file}`; rejects reads
    beyond limit before allocation; detects binary via NUL in first 8 KiB; renders
    lossy UTF-8 lines through existing `sanitize_terminal_text`; no write methods.
  - Directory listing skips hidden state dirs, sorts directories before files
    lexically, shows symlinks inert (never follows), caps each directory at 2000 rows
    plus a `Truncated` row.
- Extend `App` in `tui_fullscreen.rs`:
  - `workspace_selection` stays existing `selection: Selection`; add `files:
    Option<FileTree>`, `files_error: Option<String>`, `files_selection: Option<String>`,
    `files_scroll: usize`, `files_filter_query: String`, `files_filter_active: bool`,
    `main_view: MainView`, `main_scroll: usize`, `main_wrap: bool`, `last_navigator:
    PaneId`.
  - `enum MainView { Details, File(String) }`; selecting a Workspace node sets
    `MainView::Details`; selecting/opening a Files file sets `MainView::File(rel)`;
    moving selection in Files previews files lazily (read on selection, cache optional
    per refresh); Main title shows `Details: <selector>` or `File: <rel>`.
  - `Main` renders existing details rows or file preview rows with wrap/scroll; keep
    `detail_scroll` behavior by mapping it to `main_scroll` or renaming tests; `w`
    toggles `main_wrap` when Main focused (default on); Logs `w` remains independent.
    Esc in Main returns focus to `last_navigator` (Files if opened from Files, else
    Workspace) after modal/filter precedence; no edit/save commands exist.
  - Workspace query/execution flow stays unchanged; target/task verbs `b/t/p/r/c`
    still act on the Workspace outline selection even when Files/Main/Logs has focus;
    Files preview never changes workspace selection or triggers execution.
  - Refresh (`F5`/`Ctrl-R`) reloads `WorkspaceModel` and reopens/reloads `FileTree`
    read-only while preserving existing expanded directory paths/selection when still
    present; failures leave old model/tree intact and set sanitized status.
- Focus, filter, and mouse:
  - `Tab`/`BackTab` cycle visible panes in reading order (`Workspace -> Files -> Main
    -> Logs` in Ide; `Workspace -> Main -> Logs` in fallback modes). Mouse click inside
    any pane sets focus; wheel scrolls hovered pane without changing focus; scrollbar
    drag/track-click uses the named pane rect. `scroll_drag` cancels on layout/resize.
  - `/` filters the focused navigator: Workspace keeps existing id/selector/kind
    filter; Files matches case-insensitively on relative path of currently loaded rows
    (preserving ancestor rows so matches remain reachable); Filter mode remembers its
    navigator and Esc clears only that navigator's filter; no recursive filesystem
    search. Main/Logs `/` behaves as today (opens Workspace filter or status? design
    rule: `/` in Files filters Files; `/` in Workspace keeps Workspace; `/` in Main or
    Logs keeps current behavior of opening Workspace filter for compatibility).
  - Footer/help/action registry: add `files.open` (Enter: toggle dir or focus Main for
    file) and `main.toggle_wrap` (`w`); footer hints per focus:
    Workspace unchanged; Files `Open Enter`/`Filter /`/`Refresh F5`; Main `Scroll j/k`/
    `Wrap w`/`Back Esc`; Logs unchanged with follow/wrap/cancel. Action Palette places
    Files/Main context actions first for those focuses. Footer hit testing and
    `--no-mouse` parity remain mandatory.
- Security and data boundary:
  - Files are read through existing `FsRoot` (fd-relative, no symlink follow); no new
    crate dependency; no arbitrary path input, no glob recursion, no write/rename/delete.
  - Preview content is memory-only, never appended to Logs/events/provenance/status;
    all rendered lines pass `sanitize_terminal_text`; terminal escape/control bytes are
    escaped; preview limit applies before read; per-dir entry cap prevents runaway
    scans. Do not special-case `.env` or credential files as preview content; local
    user can read own files, but PolyOrch must not record preview text.
  - Manifest root comes from existing `find_manifest(flags.manifest.as_deref())`
    resolved directory; `FsRoot::open` failure shows an inert Files error row/message
    while Workspace/Details/Logs stay usable.
- Responsive fallback and compatibility:
  - At non-Ide widths, Files is hidden and not focusable; existing three-pane
    Workspace/Main/Logs layout remains usable. `--plain`/non-TTY/disabled paths and
    existing query/execution contracts are untouched. No persisted layout state, no
    new CLI flags/config schema in this pass.

## Risks and Mitigations

- **Cramped sidebar at 100x30:** exact geometry keeps borders minimal; both sidebar
  panes scroll; fallback hides Files below 100 cols/18 body rows; add tests at
  100x23, 100x30, 120x40, 99x30, 80x24, 60x18, 40x10, 1x1.
- **Standalone file preview security:** reuse FsRoot no-follow confinement, pre-read
  size cap, binary NUL detection, sanitization, memory-only preview, negative tests
  for symlink escape/oversized/binary/control bytes.
- **Layout/mouse regression:** isolate pure geometry in `tui_layout.rs`; existing
  scrollbar/hit/PTY tests updated from named rects; single-defect negative proofs
  before claiming green.
- **Scope creep:** no editor/tabs/dock/resizable/persistence/plugins; open items
  listed below require new rulings.

## Open Adjudications (for user walkthrough before implementation)

The task plan assumes the recommended defaults below; walk and rule these one by one
before coding:

1. **Sidebar lower pane:** `Files` stacked under Workspace (recommended) vs tabbed
   `Files | Details` vs only `Details`.
2. **Main text content:** context-driven `Details`/`File` preview (recommended) vs
   fixed Details with separate Files preview elsewhere.
3. **Logs placement:** right-region bottom under Main, sidebar full height
   (recommended, VS Code default center alignment) vs full-width bottom.
4. **Filesystem scope:** read-only lazy workspace tree via FsRoot with hidden state
   dirs/preview cap (recommended) vs config-referenced files only vs filesystem browser
   with writes (rejected now).
5. **Keymap additions:** Tab/BackTab cycle + Enter/Right/Left in Files + Esc returns
   from Main + `w` main wrap (recommended); direct digit pane jumps and panel
   collapse/zoom deferred unless ruled now.
6. **Breakpoints/ratios:** Ide at `w >= 100 && body_h >= 18` with 30/70 width and
   55/45 sidebar, 60/40 main/log split (recommended) vs another threshold.

## Sources

- Repo: `crates/polyorch-cli/src/tui_fullscreen.rs:1549-1706` (layout modes/geometry),
  `:2072-2076` (`Focus`), `:2365-2480` (`App` state), `:3520-3530` (query loading);
  `crates/polyorch-core/src/fs.rs:134-432` (`FsRoot` read-only confinement);
  `crates/polyorch-cli/src/main.rs:194` (`find_manifest`).
- VS Code UI regions and Panel alignment: `https://code.visualstudio.com/docs/getting-started/userinterface`,
  `https://code.visualstudio.com/docs/configure/custom-layout` (checked 2026-12-23,
  full pages).
- VS Code UX guideline (Panel purpose): `https://code.visualstudio.com/api/ux-guidelines/panel`
  (checked 2026-12-23, full page).
- JetBrains tool windows: `https://www.jetbrains.com/help/idea/tool-windows.html`
  (checked 2026-12-23, full page).
- lazygit configuration/panel modes: `https://raw.githubusercontent.com/jesseduffield/lazygit/master/docs/Config.md`
  (checked 2026-12-23, full raw file); guide snippet `https://lazygit.dev/docs/guide/`
  (checked 2026-12-23, search snippet; JS-rendered page).
- k9s README/logs/view keys: `https://raw.githubusercontent.com/derailed/k9s/master/README.md`
  (checked 2026-12-23, full raw file).
- Neovim windows and quickfix: `https://neovim.io/doc/user/windows/`,
  `https://neovim.io/doc/user/quickfix/` (checked 2026-12-23, full pages).
- btop layout presets: `https://raw.githubusercontent.com/aristocratos/btop/main/README.md`
  (checked 2026-12-23, full raw file).
- Atom sunset announcement: `https://github.blog/news-insights/product-news/sunsetting-atom/`
  (checked 2026-12-23, official GitHub Blog, full page).
