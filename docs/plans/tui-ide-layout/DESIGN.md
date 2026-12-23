# TUI IDE Layout Design

> **Status: adjudicated twice, 2026-12-23; implementation not started.** The first
> eight layout rulings (1-6a) and six panel-response rulings (P1-P6) are closed below.
> D80/D81/D82 remain the binding implemented TUI contract until execution is approved.

## Adjudication Summary — Layout (user-adjudicated one by one, 2026-12-23)

| # | Decision | Ruling | Key note |
|---|---|---|---|
| 1 | Left sidebar lower pane | **A** | `Workspace` on top, `Files` below; Details stays in context-driven Main. |
| 2 | Details vs file text in Main | **A** | Single context-driven Main reading board; Workspace node -> Details; Files selection -> preview/edit; no tabs. |
| 3 | Logs placement | **A** | Logs under Main only; sidebar full height. |
| 4 | Files scope/safety | **A + additions** | Lazy FsRoot-confined workspace tree; optional Show all and Edit switches, default off. |
| 4a | Editable scope (supplement) | **B** | Built-in basic UTF-8 text editor plus new file/folder, rename, confirmed delete; undo/redo; no copy/move/paste, trash/delete undo, tabs, syntax highlight, or external `$EDITOR`. |
| 5 | Keymap additions | **A** | Contextual keys, no digit pane jumps, palette/footer mirrors; panel controls added by 6a. |
| 6 | Breakpoint and ratios | **A** | Ide at `w >= 100 && body_h >= 18`; width 30/70 (sidebar clamp 28-48), sidebar 55/45, right 60/40; fallbacks hide Files. |
| 6a | Collapse/expand (supplement) | **B** | `Ctrl-B` sidebar toggle, `Ctrl-J` logs toggle, `+` maximize focused pane, `_` restore; toggles only in Ide; in-memory only. |

## Adjudication Summary — Panel Follow-up (user-adjudicated one by one, 2026-12-23)

| # | Decision | Ruling | Key note |
|---|---|---|---|
| P1 | Edit master switch | **A** | Runtime `edit_enabled` gate default false; action `files.toggle_edit` suggested key `Ctrl-E`; all write routes gated; status shows `edit:on/off`. |
| P2 | FsRoot contract direction | **A** | Strengthen `FsRoot` with additive strict-path, bounded-read, exclusive-create, exact-permission primitives; save conflict is check-before-replace (concurrent-writer window documented). |
| P3 | New-file/save text semantics | **A** | New file lives in memory until first save; existing files preserve newline/style/final newline; editing accepts only valid UTF-8; preview lossy with marker; non-UTF-8 filenames inert. |
| P4 | Show all / mode gating | **A** | `.git`, `.polyorch`, `.pixi` are view-only even with Show all + edit; editing disabled under `--dry-run`/`--frozen`; allowed under default/`--locked` when edit gate on. |
| P5 | Collapse/maximize/focus state | **A** | Region-preserving maximize (right Main/Logs or left Workspace/Files), layered visibility/maximize, remembered sidebar focus, strict Edit/modal/mouse precedence table. |
| P6 | Execution context | **A** | `b/t/p/r/c` only in Normal Workspace focus or Main showing Details; elsewhere disabled with reason; palette/footer share the same context; `x`/Ctrl-C cancel running job globally. |

No adjudication was skipped. Deferred: copy/move/paste, trash/delete undo, tabs/syntax/
formatter/search-replace, external editor, digit pane jumps, drag-resize/persisted
layout, arbitrary file writes beyond existing/new UTF-8 files.

## Goal and Boundary

Turn the full-screen TUI into a fixed semantic IDE workbench:

- **Left sidebar:** `Workspace` outline top, `Files` tree bottom; full body height.
- **Center Main:** single context-driven area: Workspace node -> `Details`; Files file ->
  read-only preview or explicit `EDIT` session; scrollable and display-width wrapped.
- **Bottom Logs:** existing event stream under Main; follow/wrap/scroll/cancel preserved.
- **Optional controls:** Show all (default off); Edit master gate (default off);
  `Ctrl-B`/`Ctrl-J` sidebar/log visibility; `+`/`_` region-preserving maximize/restore.
  All layout/edit toggles are in-memory only.
- **File operations (when edit gate on):** edit existing/new UTF-8 files <=262144 bytes,
  new file (in-memory draft until first save), new folder, rename, confirmed delete;
  basic undo/redo; no copy/move/paste.
- **Header/footer:** existing counts/status plus explicit mode indicators and
  focus-aware deterministic footer hints/clickable actions; Action Palette mirrors all
  actions and shares execution context.

Non-goals: external `$EDITOR`, plugin/dock/drag-resize/persisted layout, tabs/splits,
syntax highlighting/formatting/search-replace, trash/delete undo, copy/move/paste, LSP/
debugger, credential access, and any write path outside workspace-confined FsRoot.
`--plain`/non-TTY/disabled line mode and query/execution contracts stay unchanged.

## Current State (in-repo first-hand)

- Layout/focus/App: `crates/polyorch-cli/src/tui_fullscreen.rs:1549-1706` (3-pane
  layout geometry), `:2072-2076` (Focus), `:2359-2480` (App state), `:3520-3530`
  (query loading).
- Existing dispatch: `Ctrl-C` Normal quits (`:4682-4704`), `Ctrl-Z` suspends
  (`:4678-4680`), execution keys `:4865-4869`; footer/palette context `:2299-2333`,
  `:3589-3695`.
- Filesystem layer: `crates/polyorch-core/src/fs.rs:134-504,999-1065,1302-1325`
  (`FsRoot` reads/writes, `rename`, `remove`/`remove_dir_all`, confinement). It has no
  bounded-read, strict intermediate no-symlink, exclusive-create or exact-mode
  primitives; `write_file_with_mode` normalizes mode and `rename` fallback can replace.
- Manifest root: `crates/polyorch-cli/src/main.rs:194-218` (`find_manifest` returns
  explicit relative flags unchanged; `load_config` canonicalizes and falls back to
  `.`). `docs/derived/cli.md:153-156,213-215` states TUI launches only current
  `polyorch` and reads no credentials.

## Community and Mainstream Practice

Evidence-caliber legend: **in-repo** = repository source; **live-web-full** = official
docs/repo file fetched 2026-12-23 and read; **live-web-snippet** = search result snippet;
**model** = not used.

| Project | Observed practice | Evidence caliber | Borrow / reject |
|---|---|---|---|
| VS Code | Six workbench areas; Panel default alignment Center spans editor only; Maximize Panel fills editor area while sidebar remains; sidebar/panel visibility toggles; Explorer creates/deletes/renames; editing has save, unsaved badge, hot exit, dirty-write conflict block with Compare/Accept/Revert; `files.exclude` hides `.git` by default; `files.readonlyInclude` marks paths read-only. | live-web-full: `https://code.visualstudio.com/docs/getting-started/userinterface`, `https://code.visualstudio.com/docs/configure/custom-layout`, `https://code.visualstudio.com/docs/editor/codebasics`; live-web-snippet: `https://code.visualstudio.com/docs/reference/default-settings`, `https://code.visualstudio.com/docs/editing/tips-and-tricks` (checked 2026-12-23) | Borrow shell, minimize/maximize, explicit save/conflict, read-only path concept; reject movable/persisted layout and plugin surfaces. |
| VS Code extension UX | Panel for supporting functionality; don't put always-visible content there because users minimize it. | live-web-full: `https://code.visualstudio.com/api/ux-guidelines/panel` (checked 2026-12-23) | Logs in panel; Workspace/Files always visible in sidebar. |
| VS Code Workspace Trust | Restricted Mode disables tasks/debugging/extensions but explicitly still allows browsing/editing source code. | live-web-snippet: `https://code.visualstudio.com/docs/editing/workspaces/workspace-trust` (checked 2026-12-23) | Informs explicit product choice P4: PolyOrch dry-run/frozen still gate editing (its mode means no writes). |
| JetBrains | Tool windows around editor; show/hide shortcuts (`Alt+1..`, `Shift+Esc`), hide/restore all (`Ctrl+Shift+F12`), Esc returns to editor; Project tool window manages items. | live-web-full: `https://www.jetbrains.com/help/idea/tool-windows.html`; live-web-snippet: Project tool window docs (checked 2026-12-23) | Borrow focus return/hide; fixed four panes only. |
| lazygit | Side panels left drive one context main view; `Tab`/`Shift-Tab`, digits jump, `+`/`_` screen modes; default side width 0.3333; external editor via `e`; keys act on focused panel; `?` per-panel keys. | live-web-full: `https://raw.githubusercontent.com/jesseduffield/lazygit/master/docs/Config.md`, `pkg/config/user_config.go`; live-web-snippet: `https://lazygit.dev/docs/guide/`, `https://lazygit.dev/keybindings` (checked 2026-12-23) | Borrow context-driven Main, ~1/3 sidebar, panel-scoped execution; reject digits and external editor. |
| k9s | Table plus YAML/logs/details views; `f` toggles fullscreen; logs configurable history/wrap/autoscroll. | live-web-full: `https://raw.githubusercontent.com/derailed/k9s/master/README.md` (checked 2026-12-23) | Borrow fullscreen-able detail/log; keep existing log bounds. |
| Neovim / Vim | Windows/buffers/tabs; quickfix window ~10 lines and closable; `:w` writes buffer; external-change warning before overwrite; `writebackup`/`backupcopy` trade file attributes vs atomic rename; `fileformat` detects/preserves DOS/Unix; `nofixeol` preserves final EOL exactly; `files.insertFinalNewline`-style default off in VS Code. | live-web-full: `https://neovim.io/doc/user/windows/`, `https://neovim.io/doc/user/quickfix/`; live-web-snippet: `https://neovim.io/doc/user/editing`, `https://neovim.io/doc/user/options` (checked 2026-12-23) | Borrow explicit save/conflict/EOL preservation; reject modal editing outside explicit Edit. |
| btop | Fixed layout presets (max 9), tree/detail views. | live-web-full: `https://raw.githubusercontent.com/aristocratos/btop/main/README.md` (checked 2026-12-23) | Borrow small deterministic responsive presets, not layout editor. |
| Atom | Archived 2022-12-15; package management stopped; no security updates. | live-web-full: `https://github.blog/news-insights/product-news/sunsetting-atom/` (checked 2026-12-23) | Caution against plugin/dock/customization platform; fixed panes. |

## Three Lenses

- **Community/mainstream:** IDE grammar is fixed navigator + content + bottom panel with
  explicit visibility/maximize and standard file management; terminal tools keep few
  panes and panel-scoped keys; editors preserve line endings and guard external changes;
  VS Code hides `.git` by default and supports marking paths read-only; Atom cautions
  against overbuilding customization.
- **Long-term (v1/v2/v3+):** v1 adds a strict FsRoot foundation (`read_dir_strict`,
  `read_file_limited`, `create_file_exclusive`, `write_file_exact_mode`,
  `rename_noreplace`), fixed UI semantics and memory-only layout/edit state. v2 can add
  copy/move/paste, trash/delete undo, larger streaming preview/edit, history, syntax
  highlight, tabs, resize. v3+ would need new rulings. Growth is bounded by lazy tree,
  2000-entry/262144-byte caps, 64-step/1 MiB undo, protected state dirs and explicit
  edit/mode gates.
- **Most reasonable stand:** fixed semantic IDE shell + context-driven Main +
  region-preserving maximize + strict write primitives and explicit edit/mode gates; no
  dock/persistence/editor-platform scope.

## Region Geometry and PanelState

Header/footer rows keep D81 formulas; `LayoutMode::{Ide, Compact, Stacked, Single}`.

- **Ide** when `w >= 100 && body_h >= 18`:
  - `sidebar_w = clamp(floor(w*30/100), 28, 48)`, `main_w = w - sidebar_w`.
  - `workspace_h = floor(body_h*55/100)`, `files_h = body_h - workspace_h`.
  - `main_h = floor(body_h*60/100)`, `logs_h = body_h - main_h`.
  - Normal 100x30: sidebar 30; Workspace inner 28x11; Files inner 28x10; Main inner
    68x13; Logs inner 68x8.
  - `PanelState { sidebar_visible: bool, logs_visible: bool, maximized: Option<PaneId>,
    last_sidebar_focus: PaneId }`, default `true, true, None, Workspace`.
  - **Region-preserving maximize (P5):** `+` maximizes focus within its region:
    Main/Logs fills right region (sidebar stays); Workspace/Files fills left sidebar
    (right stays); sibling in same region hidden; another `+` or `_` clears.
  - Visibility and maximize are separate layers: hiding the currently maximized pane
    clears maximize and focuses Main/Workspace fallback; toggling another pane's
    visibility stores the flag for when maximize is restored. `_` clears only maximize,
    preserves sidebar/logs flags.
  - `Ctrl-B`/`Ctrl-J` toggle sidebar/logs. Showing sidebar focuses remembered
    `last_sidebar_focus`; showing logs focuses Logs; hiding focus returns to Main (or
    Workspace if Main hidden). Hidden pane never focusable/maximized; resize to fallback
    retains state; focus normalizes on return.
- **Compact** (`w >= 64 && body_h >= 5`, not Ide): columns Workspace/Main/Logs
  `28/30/42`; Files hidden.
- **Stacked** (`w < 64 && body_h >= 9`): vertical rows Workspace/Main/Logs `30/30/40`;
  Files hidden.
- **Single** otherwise: focused visible pane full body; Files visible only Ide. In
  fallback modes Tab still cycles visible Workspace/Main/Logs as before; in Single only
  focus-visible cycle is used but focus itself still cycles among visible panes (no
  trap).
- `w == 0 || h == 0`: no layout/draw.

## Core FsRoot Additions (Task 0, P2)

Additive in `crates/polyorch-core/src/fs.rs`; existing signatures unchanged:

- `pub struct StrictDirEntry { pub name: String, pub name_is_utf8: bool, pub kind:
  FileKind, pub mode: u32, pub size: u64 }` and
  `pub struct StrictDirListing { pub entries: Vec<StrictDirEntry>, pub truncated:
  bool }`.
- `pub fn read_dir_strict(&self, rel: &str, limit: usize) -> Result<StrictDirListing>`:
  rejects any symlink component; reads at most `limit + 1` entries then stops and sets
  `truncated`; marks non-UTF-8 names without lossy collisions.
- `pub fn read_file_limited(&self, rel: &str, limit: u64) -> Result<Vec<u8>>`: strict
  no-symlink components, no-follow leaf, reads at most `limit + 1` bytes and errors if
  exceeded; rejects non-file.
- `pub fn stat_strict(&self, rel: &str) -> Result<StatInfo>`: strict no-symlink
  intermediate components.
- `pub fn create_file_exclusive(&self, rel: &str, data: &[u8], mode: u32) ->
  Result<()>`: parent strict, `openat(O_CREAT|O_EXCL|O_WRONLY|O_CLOEXEC)`, EEXIST fails,
  fchmod exact `mode & 0o777` (special bits stripped).
- `pub fn write_file_exact_mode(&self, rel: &str, data: &[u8], mode: u32, replace:
  bool) -> Result<()>`: strict parent, temp+rename atomic replace when `replace=true`;
  preserves `mode & 0o777` exactly (special bits stripped, read-only/executable kept);
  `replace=false` fails if target exists.
- `pub fn rename_noreplace(&self, from: &str, to: &str) -> Result<()>`: strict paths;
  `renameat2(RENAME_NOREPLACE)` or atomic link+unlink fallback for files; returns error
  instead of falling back to replacing rename.
- `pub fn mkdir_strict(&self, rel: &str) -> Result<()>` / `remove_strict` /
  `remove_dir_all_strict` with strict no-symlink path components; EEXIST fails.
- Save conflict contract: `EditSession::save` re-reads with `read_file_limited`
  (limit+1), compares bytes to `original_bytes`; if changed/deleted -> refuse without
  write. Check-to-replace concurrent-writer window is a documented limitation (no OS
  CAS); tests cover sequential external change. Existing `openat2` fallback also uses
  strict per-component O_NOFOLLOW walk.

## TUI Modules and Interfaces

- `tui_layout.rs`: `PaneId { Workspace, Files, Main, Logs }` with `index`,
  `is_visible(mode, state)`, `cycle_visible(mode, state, forward)`; `PanelState`;
  `LayoutMode`; `LayoutAreas { header, body, footer_status, footer_hints, panes:
  [Rect;4], inner: [Rect;4], mode }` with `pane(id)`, `inner_pane(id)`;
  `layout_areas(area, focus, state) -> Option<LayoutAreas>`; `normalize_focus(focus,
  mode, state) -> PaneId`. Tab cycle in Single/Compact/Stacked excludes hidden Files but
  never traps (cycles visible set independent of focus rect).
- `tui_files.rs`: `FileTree` owns `FsRoot` and exposes `fs_root(&self) -> &FsRoot`;
  `open(root)`; `rows`, `toggle`, `set_expanded`, `refresh`, `set_show_all`,
  `preview`; mutations `create_file` (exclusive create; parent dir), `create_dir`,
  `rename` (noreplace), `delete` (file or recursive dir).
  - Fields: `root: FsRoot, expanded, show_all, rows, error`.
  - Constants: `FILE_PREVIEW_LIMIT_BYTES = 262_144`, `FILE_ENTRY_LIMIT = 2000`.
  - Protected state dirs `.git`, `.polyorch`, `.pixi`: always listed when `show_all`
    on, but all mutations reject any rel equal/inside them; symlinks inert; invalid
    UTF-8 names render as inert error rows.
  - `FilePreview { rel, bytes, lines, binary, truncated, invalid_utf8 }`; read preview
    via `read_file_limited(limit)`; binary if NUL in first 8 KiB; invalid UTF-8 rendered
    lossy with marker and not editable.
- `tui_edit.rs`: `EDIT_LIMIT_BYTES = 262_144`, `UNDO_STEP_LIMIT = 64`,
  `UNDO_BYTE_LIMIT = 1_048_576`.
  - `EditSession { rel: Option<String>, parent: Option<String>, name: Option<String>,
    new_file: bool, original_bytes: Vec<u8>, line_ending: LineEnding, had_final_newline:
    bool, lines: Vec<String>, cursor_row, cursor_col, dirty, undo, redo }`.
  - `LineEnding { Lf, CrLf }`. `open(root, rel)` rejects non-UTF-8/binary/oversized/
    mixed-newline (`\r` alone or mixed LF/CRLF); new draft via `new_file(parent, name)`
    with no disk access; `save(root)`:
    - new draft: exclusive create (target exists -> error, stay dirty), write LF, no
      final newline unless content ends with newline (lines model explicit flag);
    - existing: re-read current bytes via limited read, compare `original_bytes`;
      mismatch/delete -> conflict error no write; else write exact original EOL and
      final-newline flag with `write_file_exact_mode(..., mode & 0o777, true)`; update
      original bytes/dirty.
  - Editing rejects invalid UTF-8 entirely; cursor column is Unicode scalar index;
    Home/End/word wrap handled in renderer; editing commands/edit helpers from previous
    interface plus `rename_target(new_rel)` for rename updates.
- `App` state: `edit_enabled: bool` (default false; forced false under dry-run/frozen;
  toggle action `files.toggle_edit` suggested `Ctrl-E`, status shows `edit:on/off`);
  `show_all`, `panel: PanelState`, `files: Option<FileTree>`, `files_error`,
  `files_selection`, `files_scroll`, `files_filter_query`, `files_filter_active`,
  `preview_cache: Option<(String, Result<FilePreview, String>)>`, `main_view: MainView`,
  `main_scroll`, `main_wrap`, `edit: Option<EditSession>`, `last_navigator: PaneId`,
  modal state (`FilePrompt`, `ConfirmKind::Delete{rel, recursive}`,
  `ConfirmKind::Unsaved{pending: PendingAction}`).
- Root calculation: reuse canonicalized config/workspace root helper (same as
  `load_config`: canonicalize manifest/fallback `.`), not `find_manifest` parent raw.
- Main/Edit viewport: display-width soft-wrap for Details/File preview/Edit; no
  horizontal scroll; edit viewport auto-scrolls vertically to keep cursor visible;
  scrollbar reserves one right column; `w` toggles wrap for Main preview (Edit always
  wraps to keep cursor visible); Details wrap always.
- Unsaved guard: `PendingAction` enum covers Quit, ExitEdit, SelectWorkspaceNode,
  SelectFile, Refresh, FileOperation(rename/delete incl ancestor of edited rel),
  ExecutionStart, CloseEditByToggleOff, Mouse/Footer/Palette transitions. All
  transitions call `resolve_unsaved`; modal choices Save (`s`)/Discard(`d`)/Cancel
  (`Esc`); Save failure/conflict keeps buffer/modal and shows error; Discard new draft
  creates nothing; Save then pending action continues; rename updates
  `EditSession`/`MainView` rel/parent and original path; clean edit closes on delete.
  `Ctrl-C` idle in Normal/Edit enters same guard; while job running Ctrl-C cancels job
  first as today; external SIGTERM/SIGHUP cannot prompt and are documented as losing
  in-memory unsaved buffers.
- Modal/precedence table:
  1. Confirm (Delete/Unsaved) owns all keys/mouse; only its explicit controls work;
     ignores KeyEventKind::Repeat; tiny terminal shows prompt in status row with
     keyboard-only fallback; Esc cancels (Unsaved Esc = Cancel).
  2. FilePrompt (new file/folder/rename) owns printable chars/Backspace/Enter/Esc and
     swallows mouse outside/inside except click own prompt field; rejects `/`, `\`, NUL,
     control, `.`, `..`, empty.
  3. Edit mode owns all keys as text/edit controls; `?`, `:`, `Ctrl-P`, `/`, `b/t/p/r/c`
     are text; `Ctrl-S` save, `Ctrl-Z` undo, `Ctrl-Y` redo, `Esc` guard-exit; `Ctrl-C`
     cancels running job if any else guard-quit; global layout keys are text/disabled.
  4. Help / Palette / Filter modal modes as existing.
  5. Normal mode: final keymap below.
- Execution context: `execution_context(app) -> Result<Selection, &'static str>` returns
  Workspace selection only when focus Workspace or Main with `MainView::Details`;
  otherwise error reason `execution needs a Workspace target`; `b/t/p/r/c` dispatch,
  Action Palette enablement/order and footer hints all use it; while a job is running
  `x` and `Ctrl-C` cancel globally except modal/Edit rules above.
- Keymap final:
  - Global Normal: Tab/BackTab, `Ctrl-B`, `Ctrl-J`, `+`, `_`, `Ctrl-E` edit gate,
    `?`, `:`/`Ctrl-P`, `/` (Workspace or Files filter by focus; Main/Logs keeps opening
    Workspace filter as before), F5/Ctrl-R, q, Esc, no digits.
  - Workspace: existing keys + b/t/p/r/c via execution context; x cancel when running.
  - Files: j/k/Up/Down; Enter/Space toggle dir or focus Main for file; Right expand dir;
    Left collapse dir (file: focus parent? no-op); n/N/F2/Delete/e/a as earlier, all
    mutations require `edit_enabled`; a toggles Show all; `/` filters Files.
  - Main: j/k scroll, w wrap, e edit selected file (requires edit_enabled), Esc back to
    last navigator; in Details execution allowed; in File preview execution keys show
    disabled reason.
  - Edit: as modal table; no layout/palette/help keys.
  - Action Palette registry additions: `files.toggle_edit`, `files.new_file`,
    `files.new_folder`, `files.rename`, `files.delete`, `files.edit`,
    `files.toggle_show_all`, `view.toggle_sidebar`, `view.toggle_logs`,
    `view.maximize_pane`, `view.restore_layout`, `main.toggle_wrap`, `edit.save`,
    `edit.undo`, `edit.redo`; palette orders/enables by active focus/mode/context and
    shows disabled reasons (execution actions disabled outside Workspace/Main-Details;
    write actions disabled when edit gate off or protected/dry-run/frozen; `+`/`_`
    actions reflect maximize state). Footer deterministic token table per focus/mode;
    Edit hints `Ctrl-S save`, `Esc exit`, `Ctrl-Z undo`; Files includes `n/N/F2/Del/e/a`
    in compact form; status shows `edit:on/off` and `show-all:on/off`/max state.
  - Mouse mirrors keys; clicks in hidden/maximized sibling rects ignored; modal prompts/
    confirms swallow clicks outside; scrollbar drag cancels on visibility/maximize/
    selection/refresh/layout changes.

## Security and Data Boundary

- All file reads/writes through FsRoot strict primitives (Task 0); no `std::fs` writes;
  no new crate; no arbitrary path input/glob recursion/external process; TUI launches
  only current `polyorch`.
- Default read-only: `edit_enabled=false`, `show_all=false`, `edit=None`; mutations and
  Edit entry require gate on; `--dry-run`/`--frozen` force edit off; default/`--locked`
  permit only after explicit gate; `.git/.polyorch/.pixi` view-only even Show all+gate.
- New files exist only in memory until save; exclusive create; existing saves preserve
  EOL/final newline/mode `& 0o777`; conflict detected before replace; concurrent writer
  window documented (no OS CAS); mixed newline/binary/oversized/invalid UTF-8 not
  editable; non-UTF-8 names inert.
- Preview/edit contents memory-only, never logged/events/provenance/status; terminal
  controls/bidi sanitized in rendering; Show all credential boundary explicit:
  TUI never reads task/provider/plugin credentials; user-selected workspace files are
  local data and contents are not recorded. Update `derived/cli.md` wording.
- Layout/edit toggles memory-only, no config/lock/local-state schema; `--plain`/non-TTY
  unchanged; external SIGTERM/SIGHUP loss boundary documented.

## Risks and Mitigations

- Cramped 100x30: fixed geometry, region-preserving maximize, fallbacks, boundary tests.
- Write races/symlinks/mode: Task 0 strict primitives + sequential conflict tests +
  documented concurrent window; no absolute CAS claim.
- State/modal bugs: explicit PanelState/PendingAction/InputMode tables; tiny-terminal
  keyboard fallback; repeat-key ignored in confirmations; mouse swallow tests.
- Scope: only existing/new UTF-8 text files; deferred features listed above.
- Testing: bin-only crate commands use `--bin polyorch`; integration tests use
  `--test tui_exec`/`--test tui_view`; PTY coordinate constants mirrored from pinned
  geometry helper; existing Focus/Wide/Ctrl-Z tests explicitly migrated.

## Deferred / Future Rulings

- Copy/move/paste, trash/delete undo, tabs/splits/editing multiple files, syntax
  highlighting/formatting/search-replace, external `$EDITOR`, digit pane jumps,
  drag-resize/persisted layout, arbitrary binary asset creation.

## Sources

- Repo anchors: `crates/polyorch-cli/src/tui_fullscreen.rs:1549-1706,2072-2076,2299-2333,2359-2480,3589-3695,4676-4704,4858-4869,5048-5057`;
  `crates/polyorch-core/src/fs.rs:134-504,999-1065,1302-1325`;
  `crates/polyorch-cli/src/main.rs:194-218`;
  `crates/polyorch-cli/Cargo.toml:8-10`;
  `docs/derived/cli.md:153-156,213-215`;
  existing tests `crates/polyorch-cli/tests/tui_exec.rs`, `tests/tui_view.rs`.
- External sources (2026-12-23): VS Code `https://code.visualstudio.com/docs/getting-started/userinterface`,
  `https://code.visualstudio.com/docs/configure/custom-layout`,
  `https://code.visualstudio.com/docs/editor/codebasics`,
  `https://code.visualstudio.com/docs/reference/default-settings`,
  `https://code.visualstudio.com/docs/editing/tips-and-tricks`,
  `https://code.visualstudio.com/docs/editing/workspaces/workspace-trust`,
  `https://code.visualstudio.com/api/ux-guidelines/panel`;
  JetBrains `https://www.jetbrains.com/help/idea/tool-windows.html`,
  Project tool window docs;
  lazygit `https://raw.githubusercontent.com/jesseduffield/lazygit/master/docs/Config.md`,
  `https://github.com/jesseduffield/lazygit/blob/master/pkg/config/user_config.go`,
  `https://lazygit.dev/docs/guide/`, `https://lazygit.dev/keybindings`;
  k9s `https://raw.githubusercontent.com/derailed/k9s/master/README.md`;
  Neovim `https://neovim.io/doc/user/windows/`, `https://neovim.io/doc/user/quickfix/`,
  `https://neovim.io/doc/user/editing`, `https://neovim.io/doc/user/options`;
  btop `https://raw.githubusercontent.com/aristocratos/btop/main/README.md`;
  Atom `https://github.blog/news-insights/product-news/sunsetting-atom/`.
  Full pages unless marked snippet in the table above.
