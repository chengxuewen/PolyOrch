# TUI IDE Layout Design

> **Status: adjudicated twice and round-2 panel revised, 2026-12-23; implementation not
> started.** The first eight layout rulings (1-6a), six panel-response rulings (P1-P6),
> and the round-2 review mitigations below are closed in this document. D80/D81/D82
> remain the binding implemented TUI contract until execution is approved.

> **Historical D86 design record (superseded where noted by D88-D92 and D93).**
> The original D86/D87 layout design below is preserved for history. Later addenda
> and the implemented contract supersede D86 statements that fallbacks hide Files,
> that the Orca guard has zero display width, or that action rows run
> `target:<id>#<verb>`: fallback adds a fourth focusable full-body Files view with a
> footer Files/Back toggle; Files labels and Preview/Edit titles use a one-cell
> U+2800 blank guard whose layout accounts for that cell under all six markers
> (`ORCA_TERMINAL_HANDLE`, `ORCA_PANE_KEY`, `ORCA_APP_VERSION`, `ORCA_VERSION`,
> `ORCA_USER_DATA`, `ORCA_WORKSPACE_ID`); and action rows execute `target:<id>` with
> verb `<verb>`. See D93 `docs/plans/tui-hardening/DESIGN.md`.

## Adjudication Summary — Layout (user-adjudicated one by one, 2026-12-23)

| # | Decision | Ruling | Key note |
|---|---|---|---|
| 1 | Left sidebar lower pane | **A** | `Workspace` on top, `Files` below; Details stays in context-driven Main. |
| 2 | Details vs file text in Main | **A** | Single context-driven Main reading board; Workspace node -> Details; Files selection -> preview/edit; no tabs. |
| 3 | Logs placement | **A** | Logs under Main only; sidebar full height. |
| 4 | Files scope/safety | **A + additions** | Lazy FsRoot-confined workspace tree; optional Show all and Edit switches, default off. |
| 4a | Editable scope (supplement) | **B** | Built-in basic UTF-8 text editor plus new file/folder, rename, confirmed delete; undo/redo; no copy/move/paste, trash/delete undo, tabs, syntax highlight, or external `$EDITOR`. |
| 5 | Keymap additions | **A** | Contextual keys, no digit pane jumps, palette/footer mirrors; panel controls added by 6a. |
| 6 | Breakpoint and ratios | **A** | Ide at `w >= 100 && body_h >= 18`; width 30/70 (sidebar clamp 28-48), sidebar 55/45, right 60/40; fallbacks hide Files (historical D86; D93 adds full-body Files). |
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

## Round-2 Panel Review Disposition (2026-12-23)

Round 2 reported 0 Blocking and 9 unique High findings plus Medium/Low items; this
revision addresses them in the architecture/interfaces/tests below:

| Prior finding | Mitigation in this revision |
|---|---|
| Protected-dir bypass via ancestor rename/delete or nested `.git` | Component-wide protection: target, ancestors and recursive descendants scanned; `is_protected_path` reused by EditSession; nested/ancestor negative tests. |
| EditSession missing mode/new-draft state transition | `mode: u32` captured on open, `NEW_FILE_MODE=0o644`; first save exclusive creates then clears `new_file`, sets rel, records original bytes/mode; second save replaces; tests. |
| `FileTree::create_file` conflicts with draft-only new files | Removed `create_file`; only `EditSession::new_file` drafts, first save uses exclusive create; FileTree retains `create_dir`/rename/delete. |
| Preview/edit content privacy and sanitizer untested | Named privacy canary test and named preview/edit/filename sanitization + cursor-width tests added to Tasks 4-6 and proof matrix. |
| Files/Edit keymaps incomplete/non-deterministic | Complete Normal/Workspace/Files/Main/Logs/Edit/Prompt/Confirm key tables below; no "as earlier" or open questions; `a` is read-only Show all. |
| Maximize sibling focus conflict | Explicit rule: showing a same-region sibling clears maximize then focuses target; different-region toggle preserves maximize; tests. |
| Key-repeat contradiction | Explicit repeat table: Normal navigation repeat allowed, Normal command/state-changing repeat ignored; Prompt/Confirm/Unsaved ignore all repeat; Edit accepts repeat only for text/navigation, not save/undo/redo/Esc/Ctrl-S style commands; tests. |
| Wrapper/static help omitted | `polyorch.sh`, `scripts/check-entry.sh`, `help_content()` added to Task 5/6 file lists/tests/evidence. |
| Small-terminal modal fallback / modal cancel / mouse / preview truncation / non-UTF8 names / final newline / root helper / test migration | Required status-row fallback rows, modal Ctrl-C matrix, Edit mouse ownership, `read_file_bounded` prefix+truncated, escaped non-UTF8 names, split/join line model, `workspace_root(flags)` helper, explicit migration list and per-rule commands in PLAN Tasks 0-6. |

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
  `read_file_bounded`, `stat_strict`, `create_file_exclusive`,
  `write_file_exact_mode`, `rename_noreplace`, strict mkdir/remove), fixed UI semantics
  and memory-only layout/edit state. v2 can add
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
  `28/30/42`; Files hidden (historical D86; D93 adds full-body Files).
- **Stacked** (`w < 64 && body_h >= 9`): vertical rows Workspace/Main/Logs `30/30/40`;
  Files hidden (historical D86; D93 adds full-body Files).
- **Single** otherwise: focused visible pane full body; Files visible only Ide
  (historical D86; D93 adds full-body Files and four-view Tab order
  Workspace/Files/Main/Logs with a footer Files/Back toggle). In fallback modes Tab
  still cycles visible Workspace/Main/Logs as before (historical D86; superseded by
  the four-view Tab order above); in Single only focus-visible cycle is used but focus
  itself still cycles among visible panes (no trap).
- `w == 0 || h == 0`: no layout/draw.

## Core FsRoot Additions (Task 0, P2)

Additive in `crates/polyorch-core/src/fs.rs`; existing signatures unchanged. All strict
primitives reject symlinks in every intermediate component and at the leaf (`openat2`
with `RESOLVE_BENEATH|RESOLVE_NO_MAGICLINKS|RESOLVE_NO_SYMLINKS`; fallback per-component
`openat` with `O_NOFOLLOW|O_DIRECTORY` + leaf `O_NOFOLLOW`), with an internal test-only
resolver/registry hook to force fallback paths.

- `pub struct StrictDirEntry { pub name: String, pub name_is_utf8: bool, pub kind:
  FileKind, pub mode: u32, pub size: u64 }`. For valid UTF-8, `name` is verbatim;
  invalid UTF-8 bytes are ASCII-escaped as `\xNN` per byte so distinct byte names never
  collide, `name_is_utf8=false`, and FileTree marks the row inert.
- `pub struct StrictDirListing { pub entries: Vec<StrictDirEntry>, pub truncated: bool }`.
- `pub fn read_dir_strict(&self, rel: &str, limit: usize) -> Result<StrictDirListing>`:
  strict paths, stops reading after `limit+1` entries, returns first `limit` entries and
  `truncated=true`; never follows symlinks.
- `pub struct BoundedBytes { pub bytes: Vec<u8>, pub truncated: bool }`.
- `pub fn read_file_bounded(&self, rel: &str, limit: u64) -> Result<BoundedBytes>`:
  strict paths; opens `O_RDONLY|O_NONBLOCK|O_NOFOLLOW|O_CLOEXEC`, fstat-check regular file
  only (reject `FileKind::Other`/FIFO/dir/symlink without blocking), reads at most
  `limit+1` bytes, returns first `limit` bytes with `truncated=true` if over limit.
- `pub fn stat_strict(&self, rel: &str) -> Result<StatInfo>`: strict parents; leaf uses
  `fstatat(..., AT_SYMLINK_NOFOLLOW)` so a leaf symlink returns `FileKind::Symlink`
  without following.
- `pub fn create_file_exclusive(&self, rel: &str, data: &[u8], mode: u32) ->
  Result<()>`: strict parent, `openat(O_CREAT|O_EXCL|O_WRONLY|O_CLOEXEC)`, EEXIST fails
  without changing target, `fchmod(mode & 0o777)` (special bits stripped).
- `pub fn write_file_exact_mode(&self, rel: &str, data: &[u8], mode: u32) ->
  Result<()>`: strict parent, temp-file + atomic rename replacing existing, exact
  `mode & 0o777` (0444/0755 preserved; setuid/setgid/sticky stripped). No `replace=false`
  branch; new targets use `create_file_exclusive`.
- `pub fn rename_noreplace(&self, from: &str, to: &str) -> Result<()>`: strict paths;
  `renameat2(RENAME_NOREPLACE)`; fallback link+unlink for files only; directories on
  fallback return unsupported error; never falls back to replacing rename.
- `pub fn mkdir_strict(&self, rel: &str) -> Result<()>` (EEXIST fails),
  `remove_strict`, `remove_dir_all_strict` with strict no-symlink paths.
- Save conflict contract: `EditSession::save` re-reads via `read_file_bounded(limit)`,
  rejects `truncated`; if bytes differ from `original_bytes` or file missing/deleted ->
  refuse without write. Sequential external-change tests required; concurrent-writer
  window between check and replace is documented as a limitation (no OS CAS).

## TUI Modules and Interfaces

### `tui_layout.rs`

- `PaneId { Workspace, Files, Main, Logs }` with `index`, `is_visible(mode, state)`,
  `cycle_visible(mode, state, forward)`.
- `PanelState { sidebar_visible: bool, logs_visible: bool, maximized: Option<PaneId>,
  last_sidebar_focus: PaneId }` default `true,true,None,Workspace`.
- `LayoutMode { Ide, Compact, Stacked, Single }`; `LayoutAreas { header, body,
  footer_status, footer_hints, panes: [Rect;4], inner: [Rect;4], mode }` with
  `pane(id)`, `inner_pane(id)`; `layout_areas(area, focus, state) ->
  Option<LayoutAreas>`; `normalize_focus(focus, mode, state) -> PaneId`.
- Layout rules per Region Geometry; region-preserving maximize; visibility/maximize
  transitions:
  - Showing/focusing a pane in the **same region** as a maximized pane (`Main` vs `Logs`
    in right; `Workspace` vs `Files` in left) first clears `maximized`, restores that
    region, then focuses the shown pane.
  - Toggling a pane in the **other region** preserves maximize (e.g. Main maximized +
    Ctrl-B showing sidebar focuses `last_sidebar_focus`, right keeps Main maximized).
  - Hiding a currently maximized pane clears maximize and focuses Main (right) or
    Workspace (left) fallback; `_` clears maximize only, preserves sidebar/logs flags.
  - `last_sidebar_focus` updates on Workspace/Files focus; `last_navigator` (for Main
    Esc) updates on Workspace/Files focus and is separate state.

### `tui_files.rs`

- Constants `FILE_PREVIEW_LIMIT_BYTES=262144`, `FILE_ENTRY_LIMIT=2000`.
- `FileTree { root: FsRoot, expanded, show_all, rows, error }`:
  `open(root) -> Result<Self,String>`, `fs_root(&self) -> &FsRoot`, `rows()`,
  `toggle(rel)`, `set_expanded(rel, expanded)`, `refresh()`, `set_show_all(bool)`,
  `preview(rel) -> Result<FilePreview,String>`, `create_dir(dir, name) ->
  Result<String,String>`, `rename(rel, new_name) -> Result<String,String>`,
  `delete(rel) -> Result<(),String>`. **No `create_file`**: new files are draft-only
  through `EditSession`.
- `pub(crate) fn is_protected_path(rel: &str) -> bool`: true if any path component
  (including leaf) equals `.git`, `.polyorch`, or `.pixi`. Every mutation (create dir,
  rename, delete, save) rejects if target or any ancestor is protected; delete/rename of
  a directory additionally recursively scans descendants via `read_dir_strict` and
  refuses if **any** descendant path contains a protected component (e.g. repo root or
  `tools/AgentKit` containing nested `.git`, tutorial containing `.polyorch`/`.pixi`).
- `show_all=false` hides all leading-dot entries (`.env`, `.npmrc`, `.git`,
  `.polyorch`, `.pixi`, etc.); `show_all=true` shows them but protected dirs remain
  view-only, symlinks inert, non-UTF-8 names inert.
- `FileRow { rel, label, kind: FileRowKind, depth, expanded }`,
  `FileRowKind::{Dir,File,Symlink,Other,Truncated,Error}`; `FilePreview { rel, bytes,
  lines, binary, truncated, invalid_utf8 }`.
- Preview uses `read_file_bounded(limit)`; `truncated` reflects prefix truncation;
  binary if NUL in first 8 KiB; invalid UTF-8 rendered lossy with marker; `Other` rows
  inert.
- Names: single UTF-8 component for mutations; reject empty, `.`, `..`, `/`, `\`, NUL,
  control chars.

### `tui_edit.rs`

- Constants `EDIT_LIMIT_BYTES=262144`, `NEW_FILE_MODE=0o644`, `UNDO_STEP_LIMIT=64`,
  `UNDO_BYTE_LIMIT=1048576`. `LineEnding::{Lf, CrLf}`.
- Line model (no `had_final_newline`): `lines: Vec<String>` is the exact split on the
  uniform EOL, keeping trailing empty elements (`"" -> [""]`, `"a\n" -> ["a",""]`,
  `"a\n\n" -> ["a","",""]`, `"a" -> ["a"]`); serialization is `lines.join(eol)`.
  This preserves trailing newlines, empty files and lets Enter/Backspace/Delete at line
  boundaries add/remove final newline naturally; open->save unchanged bytes identical.
- `EditSession { rel: Option<String>, parent: Option<String>, name: Option<String>,
  new_file: bool, mode: u32, original_bytes: Vec<u8>, line_ending: LineEnding, lines,
  cursor_row, cursor_col, dirty, undo, redo }`.
- `open(root, rel)`: reject protected path, binary/oversized/invalid UTF-8/mixed LF+CRLF
  or lone `\r`; read via `read_file_bounded` and reject `truncated`; capture
  `mode = stat_strict(rel).mode & 0o777`, `original_bytes`, EOL, lines; `new_file=false`.
- `new_file(parent, name)`: validates name/parent, checks protected path; draft only
  (`rel=None`, `parent/name` set, `new_file=true`, `mode=NEW_FILE_MODE`, `lines=[""]`,
  `line_ending=Lf`, empty `original_bytes`, no disk access).
- Editing methods: `insert_char`, `insert_newline`, `backspace`, `delete_forward`,
  `move_left/right/up/down`, `home`, `end`, `page_up/page_down(viewport)`, `undo`,
  `redo`, `text`, `rename_target(new_rel)`, `is_dirty`; cursor col is Unicode scalar
  index; undo pushes snapshot before edit, clears redo, drops oldest when >64 steps or
  >1 MiB retained bytes (documented deterministic policy).
- `save(root)`: re-check `is_protected_path` for the final rel; if `new_file`, verify
  path non-protected/not exists via `create_file_exclusive(rel, bytes, mode)`; on
  success set `new_file=false`,
  `rel=Some(join(parent,name))`, `parent=None/name=None`, update `original_bytes`,
  `dirty=false` (second save follows existing path). Existing: re-read current via
  `read_file_bounded`; missing/truncated/different bytes -> conflict error keeping
  buffer/dirty; else `write_file_exact_mode(rel, bytes, self.mode & 0o777)`; update
  original bytes/dirty. `rename_target` rejects protected paths and updates
  rel/parent/name; ancestor rename/delete updates rel prefix in App.
- Save failure/conflict during unsaved guard keeps EditSession and modal state open.

### App state, execution context, modals, guards, render

- `App` fields: `edit_enabled: bool` (default false), `edit_lock: Option<&'static str>`
  (`Some("dry-run")`/`Some("frozen")`; `can_edit()` returns Err when lock present or gate
  off; all keyboard/mouse/footer/palette enablement uses it), `show_all`, `panel:
  PanelState`, `files: Option<FileTree>`, `files_error`, `files_selection`,
  `files_scroll`, `files_filter_query`, `files_filter_active`,
  `preview_cache: Option<(String, Result<FilePreview,String>)>`, `main_view: MainView`,
  `main_scroll`, `main_wrap`, `edit: Option<EditSession>`, `last_navigator: PaneId`,
  modal state.
- `workspace_root(flags: &Flags) -> Result<PathBuf, PolyError>` helper in `main.rs`
  extracted from `load_config` canonicalize/fallback `.` logic; `build_file_tree` uses
  it; relative/positional/symlinked manifest tests.
- Modal enums:
  `enum FilePrompt { NewFile { parent: String }, NewFolder { parent: String }, Rename
  { rel: String } }` with `input: String` stored separately in App;
  `enum PendingAction { Quit, ExitEdit, SelectWorkspaceNode(Selection),
  SelectFile(String), Refresh, FileOp(FileOpKind), ExecutionStart, CloseEditByToggleOff
  }`; `enum ConfirmKind { Delete { rel: String, recursive: bool }, Unsaved { pending:
  PendingAction }, Clean { target: Selection } }`.
- Unsaved guard covers all pending actions including q, Ctrl-C idle, Esc exit edit,
  selection/focus transitions via mouse/footer/palette, refresh, rename/delete of edited
  file or ancestor dir, execution start, closing edit via gate toggle; guard Save
  conflict keeps modal/buffer; Discard new draft leaves no file; Save then continues
  pending action; rename/delete updates EditSession.rel/MainView/parent/name.
- `execution_context(app) -> Result<Selection, &'static str>`: require focus Workspace or
  focus Main with `MainView::Details`, otherwise `execution needs a Workspace target`;
  then enforce existing selection/verb rules (target verbs b/t/p/r/c; task only r —
  `task supports run only (r)`; config/section/reference -> existing read-only/select
  reason). Palette/footer share this exact function/reasons.
- `render_line` pipeline for Details/preview/Edit/filenames: sanitize FIRST, compute
  display width with `UnicodeWidthChar`/existing display helper (tab width 1), wrap at
  inner width (reserve right column for scrollbar when overflowing); Edit always wraps;
  cursor visual cell = display width of sanitized prefix up to cursor scalar index; the
  viewport auto-scrolls vertically so the cursor's wrapped visual row stays visible.
  Tests cover CJK/emoji/combining/zero-width/tab/ESC/bidi sanitized expansion/line end.
- Preview cache: set on file selection; reused on draws for same rel+show_all; cleared
  on selection change/refresh/show_all toggle/edit start/save; `main_lines` reads cache
  or populates via FileTree preview.
- Tiny terminal modal rendering: if popup geometry fits (w>=... h>=...), popup; else
  render modal line in `footer_hints` row when present, else `footer` absent -> render
  in last header row; 0x0 draws nothing; keyboard controls always active; tests
  40x10/20x4/10x3/1x1.

### Final keymap (complete)

- **Global Normal (all modes):** `Tab`/`BackTab` cycle visible panes; `Ctrl-B`
  sidebar toggle (Ide only; elsewhere status `layout controls require wide layout`);
  `Ctrl-J` logs toggle (Ide only); `+` maximize focused pane (Ide only); `_` restore
  normal (Ide only); `Ctrl-E` toggle edit gate (disabled if edit_lock with reason; if
  turning off while Edit dirty -> unsaved guard); `?` help; `:`/`Ctrl-P` Action Palette;
  `/` filter focused navigator (Workspace or Files; Main/Logs maps to Workspace filter);
  `F5`/`Ctrl-R` refresh; `Ctrl-Z` suspend UI (outside Edit; Help/Palette/Filter retain
  existing suspend behavior); `q` quit via guard; `Esc` precedence (modal -> filter
  clear -> Main back to last_navigator -> clear status); `x` cancel running job if any
  else status `no running execution`; `b/t/p/r/c` via `execution_context`.
- **Workspace focus:** existing `j/k/Up/Down/PgUp/PgDn/Home/End`, `Enter/Space/Right/Left`,
  `/` filter; execution keys via context.
- **Files focus:** `j/k/Up/Down/PgUp/PgDn/Home/End` select; `Enter` or `Space` toggles
  dir expand/collapse or focuses Main preview for file; `Right` expands dir (file:
  no-op); `Left` collapses dir (file: no-op); `n` new-file prompt (requires edit gate;
  parent selected dir or selected file's dir); `N` new-folder prompt (requires gate,
  creates dir on Enter); `F2` rename prompt (requires gate); `Delete` delete confirm
  (requires gate; recursive dir shows recursive warning); `e` edit selected file
  (requires gate; opens EditSession and focuses Main editor); `a` toggle Show all
  (read-only toggle works with edit gate off); `/` Files filter; `Esc` clear filter else
  status.
- **Main focus:** `j/k/Up/Down/PgUp/PgDn/Home/End` scroll; `w` toggle Main preview wrap;
  `e` edit current file preview (requires gate; protected/dir/binary/oversized/mixed
  show reason); `Esc` back to `last_navigator`; Details view allows execution_context;
  File preview/Edit/Main with no file show disabled execution reason; `/` maps Workspace
  filter.
- **Logs focus:** `j/k/Up/Down`, `PgUp/PgDn/Home/End` scroll; `f` follow toggle; `w` log
  wrap toggle; `x` cancel running job if any; `Esc` clears status; execution keys
  disabled with `execution needs a Workspace target` (x/Ctrl-C cancel remains global).
- **Edit mode (modal, owns keys):** printable chars (including `? : / b t p r c n N a j
  k h l w q x e` etc, any non-control char) insert; `Enter` newline; `Tab` inserts two
  spaces; `Backspace` delete left; `Delete` delete forward; arrows/Home/End/PgUp/PgDn
  cursor/page; `Ctrl-S` save; `Ctrl-Z` undo; `Ctrl-Y` redo; `Esc` guard exit edit;
  `Ctrl-C` cancels running job if any else guard exit edit; all other control/function
  keys (`Ctrl-B/Ctrl-J/Ctrl-E/+/_/?/:/Ctrl-P/F5/Ctrl-R/F2/...`) ignored (no layout,
  palette, help, filter, execution). `Ctrl-Z` outside Edit suspends UI as before.
- **Modal precedence:** Confirm (Delete/Unsaved/Clean) > FilePrompt > Edit >
  Help/Palette/Filter > Normal. Confirm owns keys/mouse, only Cancel/Confirm controls
  work; files prompt owns text input/Enter/Esc/Ctrl-U clear. No other modes can open
  while Confirm/Prompt active.
- **Repeat policy:** `KeyEventKind::Repeat` ignored for all Confirm/Prompt/Unsaved
  modals; Normal accepts Repeat only for navigation keys (`j/k/Up/Down/PgUp/PgDn/Home/
  End`, scroll) and ignores Repeat for state-changing/command keys (`n/N/F2/Delete/e/a/
  Ctrl-E/Ctrl-B/Ctrl-J/+/-_/Enter/q/x/b/t/p/r/c//?/:`); Edit accepts Repeat for text
  chars/Backspace/Delete/arrows/Home/End/PgUp/PgDn/Tab and ignores Repeat for
  Ctrl-S/Ctrl-Z/Ctrl-Y/Esc/Ctrl-C; palette clean confirmation folded into Confirm
  repeat-ignore; tests for held trigger keys and modal confirms.
- **Mouse:** mouse clicks hit only visible named pane rects; hidden/maximized sibling/
  zero rects ignored; wheel scrolls hovered visible pane; scrollbar drag/track click
  per pane and cancels on show-all/edit gate/layout visibility/maximize/Main view/
  selection/refresh/wrap/follow/modal open/resize/suspend/signal; Edit mode swallows
  all clicks/footer/scrollbar events and only wheel over Main scrolls edit viewport;
  Confirm renders clickable Cancel/Confirm buttons (popup geometry only), swallows
  outside clicks, ignores wheel; Prompt click focuses its input field and swallows
  outside; tiny terminal has no popup mouse controls (keyboard only).
- **Footer/status exact contract:**
  - Status row when present (`footer_rows==2`): base = modal prompt if active else
    stored status if non-empty else `ready focus:<Pane>`; always append
    `"  edit:<on|off>  all:<on|off>  max:<Pane|none>"` when width >= 60, or
    `"  e:<on|off> a:<on|off> m:<Pane|none>"` when width < 60; truncate from right if
    needed. `footer_rows==1` hints row leading text = modal prompt if active else
    `focus:<Pane>` with compact state suffix; `0` rows no status/modal text (tiny fallback
    renders modal in header row). State indicators update on Ctrl-E/a/+_/Ctrl-B/J.
  - Footer hints deterministic required/optional tokens:
    - Workspace: required `Tab focus`, `Actions Ctrl-P`, `? help`, `q quit`; optional
      existing Build/Test/Run/Filter action hints.
    - Files: required same; optional `Open Enter`, `New n`, `Folder N`, `Rename F2`,
      `Delete Del`, `Edit e`, `All a`, `Filter /`.
    - Main: required same; optional `Scroll j/k`, `Wrap w`, `Edit e`, `Back Esc`,
      `Filter /`.
    - Logs: required same; optional `Scroll j/k`, `Follow f`, `Wrap w`, `Cancel x`.
    - Edit: required `Ctrl-S save`, `Esc exit`, `Ctrl-Z undo`, `Ctrl-Y redo`; optional
      `Arrows move`, `Enter newline`, `Tab spaces`.
    - Prompt: `Enter confirm`, `Esc cancel`, `Ctrl-U clear`; Confirm: `Y/Enter confirm`,
      `N/Esc cancel`; Unsaved: `s save`, `d discard`, `Esc cancel`.
    - Compact width <48 uses shortened tokens (`Tab`, `Acts`, `?`, `q`); omission by
      priority; `--no-mouse` parity tests; 100x30/60x18/40x10 expected tokens pinned.
  - Action Palette order/enablement: Workspace target actions first; Files
    open/new/folder/rename/delete/edit/show-all/filter/refresh/help; Main
    wrap/edit/back/filter/refresh; Logs follow/wrap/cancel; Edit mode cannot open
    palette (so no edit.save/undo/redo palette entries); modal modes not paletted.
    Disabled reason strings: `editing is off (Ctrl-E)`, `editing disabled in this mode`,
    `protected state directory is read-only`, `execution needs a Workspace target`,
    `task supports run only (r)`, existing config/read-only/no-selection reasons.
    `+`/`_` are separate actions `view.maximize_pane`/`view.restore_layout`; all actions
    disabled with `layout controls require wide layout` in fallback modes.
- **Execution context:** as above; `x`/Ctrl-C cancel while job running globally (Ctrl-C
  in Confirm/Prompt/Edit cancels job first and keeps modal/Edit open; if no job, Ctrl-C
  in Confirm cancels, in Prompt cancels prompt, in Edit guard-exits, Normal/Help/
  Palette/Filter follows existing close/quit rules); `x` only Normal/Logs while running;
  modal/Edit key matrix tested.

## Security and Data Boundary

- All file reads/writes use Task 0 FsRoot strict primitives; no `std::fs` writes; no new
  crate; no arbitrary path input/glob recursion/external process; TUI launches only
  current `polyorch`.
- Default read-only: `edit_enabled=false`, `edit_lock` enforced for `--dry-run`/`--frozen`
  (dry-run full-screen is gated to line mode by D80; App-unit tests cover dry-run lock,
  PTY covers frozen), `show_all=false`, `edit=None`; `can_edit` used by every
  keyboard/mouse/footer/palette route; edit gate off/locked refuses all writes.
- Protected state dirs `.git/.polyorch/.pixi` view-only with Show all+edit; target,
  ancestors and recursive descendants checked in FileTree and `is_protected_path` in
  EditSession; Show all hides all leading-dot entries when off, shows them when on;
  docs state TUI never reads task/provider/plugin credentials and selected local files'
  contents are memory-only/not recorded.
- New files draft-only until exclusive save; existing saves preserve split/join EOL
  style and final newline exactly, mode `& 0o777` (0444/0755 preserved; special bits
  stripped), new default `0o644`; binary/oversized/invalid UTF-8/mixed-newline not
  editable; non-UTF-8 filenames inert; preview truncation uses `read_file_bounded`;
  conflict check uses prefix read and sequential tests; concurrent-writer window
  documented (no OS CAS); `write_file_exact_mode` only replacement, `create_file_exclusive`
  and `rename_noreplace` no-overwrite; strict fallback branches forced in core tests.
- Preview/edit contents memory-only, sanitized before display; cursor/display cells
  computed after sanitization; named tests for privacy canary (logs/events/provenance/
  status) and preview/edit/filename sanitization; no terminal controls/bidi leak.
- Layout/edit gates memory-only, no schema changes; `--plain`/non-TTY unchanged;
  external SIGINT/SIGTERM/SIGHUP cannot prompt and are documented as losing memory-only
  unsaved buffers; raw Ctrl-C is a key event handled by guard matrix.

## Risks and Mitigations

- Cramped 100x30: fixed geometry, region-preserving maximize, fallbacks, boundary tests.
- Write races/symlinks/mode: Task 0 strict primitives incl forced fallback tests +
  sequential conflict/ancestor protected-dir tests + documented concurrent window.
- State/modal bugs: explicit PanelState/PendingAction/InputMode/repeat/mouse tables;
  same-region sibling maximize rule; tiny terminal fallback rows; repeat ignore tests.
- Testability: bin-only commands use `--bin polyorch`; integration `--test tui_exec`/
  `--test tui_view`; root `workspace_root` helper; resize-aware PTY parser/focus-aware
  ide_rect; migration list for old Focus/Wide/Ctrl-Z/action-count/Events-title/wrapper
  tests.
- Scope: only existing/new UTF-8 files; deferred list unchanged.

## Deferred / Future Rulings

- Copy/move/paste, trash/delete undo, tabs/splits/editing multiple files, syntax
  highlighting/formatting/search-replace, external `$EDITOR`, digit pane jumps,
  drag-resize/persisted layout, arbitrary binary asset creation.

## D88 Panel-Level Collapse/Zoom Addendum (2026-12-24)

Supersedes D86 6a keys and visibility semantics: per-pane collapse is explicit via
`collapsed: [bool; 4]` (Workspace/Files/Logs; Main never collapsed) with a one-line
clickable stub and a one-column `W`/`F` recovery rail when both sidebar panes collapse;
temporary within-region zoom is separate via `zoomed: Option<PaneId>` toggled by `z`
(replaces `+/_`). `h` folds/expands the focused tool pane; Enter/Space expands a focused
collapsed stub. Pane title borders expose clickable `[▾/▸]` fold and `[□/▣]` zoom
buttons (Main only zoom). Double-clicking a Files file row opens its preview in Main
inside TUI (500 ms threshold; never launches external tools); under Orca terminals
with any of the six markers (`ORCA_TERMINAL_HANDLE`, `ORCA_PANE_KEY`,
`ORCA_APP_VERSION`, `ORCA_VERSION`, `ORCA_USER_DATA`, `ORCA_WORKSPACE_ID`) file labels
and Preview/Edit titles carry a one-cell U+2800 blank guard whose layout accounts for
that cell so Orca's host file-tap popup does not steal clicks. `Ctrl-B`/`Ctrl-J` are removed from the primary keymap; layout
commands remain in Action Palette. Status suffix is
`edit:<on|off>  all:<on|off>  zoom:<Pane|none>` (compact `e:/a:/z:`). Fallback modes
reject `z`/`h` with `layout controls require wide layout` and retain state. Based on
2026-12-24 mainstream references: VS Code Custom Layout (Maximize Panel chevron and
Toggle Maximized Panel command), JetBrains Tool Windows (header hide button and
persistent tool window bar), tmux(1) (`z` zoom toggle); details in D88.

## D89 Hidden Directories Addendum (2026-12-24)

Files displays leading-dot directories (including `.pixi`, `.polyorch`, `.git`) by
default even with `show_all=false`; hidden leading-dot files still require `Show all`
(`a`). Protected state directories remain view-only and mutation checks are unchanged.

## D90 Details Action Bar Addendum (2026-12-24)

Details renders a fixed one-row action bar above the scrollable detail content (content
and scrollbar geometry reserve that row). Target selection shows the existing
Build/Test/Pack/Run/Clean actions; task selection shows Run; read-only config nodes,
sections, and references show none; a running execution appends Cancel while execution
actions stay disabled with their existing reasons. Buttons come from `ACTIONS` and
`palette_action_enabled`; full `[Build b]` labels fall back to compact `[b]` when
narrow. Mouse clicks focus Main and activate the same dispatch path (Clean keeps its
confirmation); disabled clicks/focus report `action disabled: <reason>`. In Main
Details, Left/Right move button focus (none -> first on Right, last on Left; clamped),
Enter activates the focused button, and Esc clears button focus before leaving Main.
No Configure action is shown (no v1 configure execution verb); no schema/dependency
changes.

## D91 Logs Action Bar Addendum (2026-12-24)

Logs renders a fixed one-row action bar above scrollable log content (content viewport,
scrollbar geometry, and drag mapping reserve the row): `[Clear l]`, `[Follow f]`,
`[Wrap w]`, `[Top g]`, `[Bottom G]`, with compact `[l] [f] [w] [g] [G]` fallback. Actions
come from `ACTIONS` and `palette_action_enabled`; mouse clicks and Left/Right + Enter
share that path, Esc clears button focus first, and direct Logs keys `l`/`g`/`G` mirror
Clear/Top/Bottom while `f`/`w`/Home/End remain. Clear empties the in-memory log buffer
and resets follow/anchor/scroll with status `logs cleared`, but never deletes
`.polyorch/runs` artifacts; Clear/Top/Bottom are disabled with explicit reasons when
logs are empty. No schema/dependency changes.

## D92 Workspace Target Actions Group Addendum (2026-12-24)

Decision D92 adds an optional secondary tree entry without replacing the Details action
bar: every target row is expandable and shows a default-collapsed `Actions` group with
Build/Test/Pack/Run/Clean (`ActionGroup`/`TargetAction` rows). Selecting an action row
keeps parent target Details and highlights the matching action-bar button; Enter or
mouse click runs `target:<id>` with verb `<verb>` with existing Clean confirmation/guards; direct
`b/t/p/r/c` keys still act on the parent target, and target-level state stays on the
parent row. Supported verbs come from an additive `describe` field projected from
adapter capability cards (process uses per-verb manifest tables), stored in the query
schema/fixture/golden; unsupported verbs stay listed as `(disabled)` and report
`action disabled: <reason>` consistently across tree selection, action bar, Palette,
footer, and shortcuts. No config schema or dependency changes.

## Sources

- Repo anchors: `crates/polyorch-cli/src/tui_fullscreen.rs:1549-1716,2072-2076,2299-2333,2359-2480,3542-3562,3589-3695,4676-4704,4858-4869,5048-5057`;
  `crates/polyorch-core/src/fs.rs:134-504,999-1065,1302-1325`;
  `crates/polyorch-cli/src/main.rs:194-218`;
  `crates/polyorch-cli/Cargo.toml:8-10`;
  `docs/derived/cli.md:153-156,213-215`;
  existing tests `crates/polyorch-cli/tests/tui_exec.rs`, `crates/polyorch-cli/tests/tui_view.rs`; wrapper/static help `polyorch.sh:58-99`, `scripts/check-entry.sh:53`.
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
