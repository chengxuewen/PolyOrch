# TUI Hardening Design and Adjudications

> **Status: adjudicated by delegated ruling and two user-adjudicated walkthrough
> rounds (D93, 2026-12-24); plan revised 2026-12-24; implementation not started.**
> D80/D81/D82/D86-D92 remain the implemented TUI baseline. This document and
> [`./PLAN.md`](./PLAN.md) are the executable hardening contract.

## Scope

In scope: full-screen TUI implementation and tests under
`crates/polyorch-cli/src/tui*.rs`, `crates/polyorch-cli/src/main.rs`,
`crates/polyorch-cli/src/tui_fullscreen/tests.rs`,
`crates/polyorch-cli/tests/tui_*.rs`, `crates/polyorch-core/src/fs.rs`,
`polyorch.sh`, `scripts/check-entry.sh`, TUI docs/plans/evidence, and D93
clarifications in `.agents/memorys/decisions.md`.

Out of scope: new features deferred by design (tabs/multi-buffer, search/replace,
syntax highlighting/formatting, copy/move/paste, trash/delete undo, external
`$EDITOR`, conflict reload/compare UI, run history, persisted layout/keymap
customization, file/target quick-open picker, plugin/IDE surfaces, broader
App/render split). No config or lock schema change; no new dependency; no
push/public release/remote CI claim. The query schema keeps its additive optional
`verbs` field and does not change shape.

## Evidence Basis (checked 2026-12-24, live-web primary pages)

- VS Code Custom Layout: <https://raw.githubusercontent.com/microsoft/vscode-docs/refs/heads/main/docs/configure/custom-layout.md>
  (title-bar visibility controls, maximize-panel chevron/command, layout controls).
- lazygit Config: <https://raw.githubusercontent.com/jesseduffield/lazygit/master/docs/Config.md>
  and Keybindings: <https://raw.githubusercontent.com/jesseduffield/lazygit/master/docs/keybindings/Keybindings_en.md>
  (configurable side panels/keybindings, focused panel expansion, mouse-capture note).
- Yazi config: <https://yazi-rs.github.io/docs/configuration/yazi/> and Quick Start:
  <https://yazi-rs.github.io/docs/quick-start> (panel ratios, hidden toggle, copy/cut/paste,
  filter/find/search, tabs, preview scrolling).
- Helix pickers/keymap: <https://docs.helix-editor.com/pickers.html>,
  <https://docs.helix-editor.com/keymap.html> (fuzzy file/global pickers, splits, undo checkpoints).
- Neovim editing: <https://neovim.io/doc/user/editing/> (external-change warning,
  `:checktime`/`autoread`).
- k9s README: <https://raw.githubusercontent.com/derailed/k9s/master/README.md>
  (YAML/logs/details views, fullscreen `f`, log wrap `w`, aliases/commands).
- Ratatui Component Architecture:
  <https://ratatui.rs/concepts/application-patterns/component-architecture/>
  (state/event/render co-location reference; PolyOrch splits by responsibility without a framework rewrite).

## Binding Decisions (D93 + two walkthrough rounds)

| # | Decision | Ruling |
|---|---|---|
| R1 | Scope/priority | Fix correctness, safety, UX, and evidence gaps before new features; keep fixed semantic IDE shell, thin frontend, default read-only/edit gate, no new dependency/config/lock change; defer v2 features listed above. |
| R2 | Action/verb engine | `tui_action.rs` is the only action/verb metadata source: 36 actions including `view.focus_files`; one `dispatch_action`/`execute_action` entry shared by keys/palette/footer/Details/Logs action bars/tree rows; one Clean confirmation path; all disabled errors use `action disabled: <reason>`; palette closes before Clean confirm; tree action rows set selection before dispatch. |
| R3 | Clean confirmation | Every Clean entry point, including direct `c`, opens `ConfirmKind::Clean` and starts nothing; `execute_action("target.clean")` runs only after confirmation and current-target/enablement check. |
| R4 | Modifier/modal discipline | Normal bare commands require no CONTROL/ALT; explicit Ctrl-C/Z/E/P/R/U only; Confirm/Prompt reject CONTROL/ALT except global Ctrl-C and Prompt Ctrl-U clear; Ctrl-Z is undo only in Edit and ignored in Confirm/Prompt; Task 1b owns Normal keys, Task 4 owns all Confirm/Prompt keys+modals. |
| R5 | Capability | App has one `capabilities: HashMap<NodeKey, TargetCapability>` enablement source; `main.rs` internal batch helper loads config once per refresh and fills all targets; selected `describe` success updates the same key; `Unknown` fails closed with `target capability unknown (describe unavailable)`; only explicit selection/refresh retries `Unknown`/cached `Err`, never draw; `DescribeInfo` is display/details only. |
| R6 | Layout/fallback | Keep Ide ratios. `layout_areas` rects are disjoint/zero. Fallback four focusable views in Tab order Workspace -> Files -> Main -> Logs; when Files focused in fallback it renders full-body; Single title index is Workspace 1/Files 2/Main 3/Logs 4; Stacked requires `body_h >= 12`; fallback hides title collapse/zoom controls and ignores retained collapse/zoom for key handling while preserving retained state for return to Ide. Fallback Esc stays uniform (filter/status clear); fallback footer has clickable `Files`/`Back` toggle via `view.focus_files` switching Files and `last_non_files_focus`. Help/Palette without popup geometry render a single fallback line and keep keyboard operation. |
| R7 | Prompt/Unsaved modals | Prompt validation errors render as a separate visible `error: <sanitized>` row (popup or footer/header fallback), clear on typing/Backspace/Ctrl-U/Esc/Ctrl-C. NewFile submit validates via core strict existence: Missing only creates draft; Exists -> `file already exists`; Other errors -> `cannot check file: <reason>`; first save exclusive create remains TOCTOU guard. Unsaved modal: >=33 inner cols full `[ Save ]  [ Discard ]  [ Cancel ]`; 25-32 single-space `[Save] [Discard] [Cancel]`; <25 text-only keyboard hint; hit rects reset every frame, Discard only for Unsaved; keys `s`/`Enter` save, `d` discard, `Esc`/Ctrl-C cancel; Delete/Clean keep `[ Cancel ]  [ Confirm ]` with Y/Enter confirm and N/Esc cancel; modal buttons never accept Ctrl/Alt. |
| R8 | Execution/streams | Internal `StreamSource`/events (`Data/Eof/Pending/Err`) with production fd+poll wrapper; `read_bounded_lines` emits final unterminated buffered data once on EOF or read error; early closed pipes wait with bounded sleep and test-only idle counter (no tight loop); force-cancel order is abort child group -> drop receiver -> join; every non-normal exit (draw/poll error included) aborts child group; fullscreen execution gate checks `App.disabled` for all start paths; cancel is allowed only when a job is running. Test hooks are `#[cfg(test)]`/`cfg!(debug_assertions)` only. |
| R9 | Editing | `EditSession::open` stats first and rejects no-write-bit (`mode & 0o222 == 0`) files as `file is read-only`; insert/newline enforce `EDIT_LIMIT_BYTES` on disk-EOL serialized bytes and reject with `file exceeds edit limit` leaving buffer unchanged; `insert_tab` is one undo snapshot; undo entries store lines+cursor and group consecutive printable insertions, restore cursor; clean non-new save returns `no changes` without reading/writing; CRLF preview strips one trailing `\r` per display line; exact-width end cursor renders; Edit reserves last column for scrollbar when overflowing and is wheel-only. |
| R10 | Files/security/durability | Protected path precedence: `action disabled: protected state directory is read-only`; ordinary no-write-bit file: `action disabled: file is read-only`; both rows show `[ro]`; `main.edit` stats the current file. Protected scan fails closed on non-UTF-8 entries, per-directory listing truncation, 100,000 entry global budget, and depth 64 with explicit messages. `FileTree::rename/delete` use `stat_strict` current kind and reject symlink/other; F2/Delete use `dispatch_action("files.rename"/"files.delete")`. `outline_click` uses `focus_pane`; Esc clears focused filter first. Sanitizer escapes U+00AD, U+180E, U+2060, U+FFF9-FFFB, U+FE00-FE0F, U+E0100-E01EF. Core strict write/create return `WriteOutcome::{Synced, DurabilityUnsupported, DurabilityUnconfirmed}`: file `fchmod` before `sync_all`, Linux parent `fsync`; `EINVAL/ENOTSUP/EOPNOTSUPP` -> `DurabilityUnsupported`, other parent fsync errors -> `DurabilityUnconfirmed`, `Err` only if not committed; committed new file is never unlinked for unconfirmed durability; `EditSession::save` reconciles saved state/status for all three outcomes. Failpoint/spy tests mandatory. SIGQUIT restore remains documented limitation. |
| R11 | Docs/evidence | Fix DESIGN/PLAN statuses/superseded D86 sections; sync wrapper `polyorch.sh tui -h` and marker gates; Orca `U+2800` is a one-cell blank guard whose layout is compensated (not zero width), Preview and Edit titles guarded, all six markers exact, env detection injectable; fix evidence `#[ignore]` predicate; scope `target:<id>` prose change to TUI execution prose only (CLI selector grammar stays); clarify D92 query-schema wording under D93; real Orca GUI acceptance remains open. |
| R12 | Structure | Task 1 split into 1a (registry/verbs/dispatch/shared surfaces/Clean) and 1b (Normal key map/modifier discipline/direct execution). Extract `tui_action.rs` and `tui_terminal.rs`; move inline fullscreen tests to `tui_fullscreen/tests.rs`; broader App/render split deferred to v2. |

## Exact Behavioral Contracts

### Action/verb registry and dispatch

- `tui_action.rs` defines:
  - `pub(crate) struct ActionDef { id: &'static str, title: &'static str, shortcut: Option<&'static str>, footer_label: &'static str }`;
  - `pub(crate) struct TargetVerbDef { verb: &'static str, action_id: &'static str, shortcut: &'static str, footer_label: &'static str }`;
  - `TARGET_VERBS` (5 entries) + non-target action table; `all_actions() -> Vec<ActionDef>` combines derived target entries + non-target actions (36 total); `action_def(id)`, `target_action_verb(id)`, `target_unsupported_verb_reason(verb)`, `target_action_ids() -> &'static [&'static str]`.
- Target metadata (id/shortcut/label/reason) exists only in `TARGET_VERBS`; target action entries in `all_actions()` are derived from it. Exact id list is tested as 36 in existing order plus `view.focus_files`.
- `view.focus_files`: no shortcut; title `Focus Files`; footer label `Files` (footer displays `Back` when fallback Files focused); enabled in Normal (and palette; context order workspace/focus-files), blocked by modal precedence. Ide: focus Files and expand if collapsed. Fallback: if focus != Files focus Files; if focus == Files focus `last_non_files_focus`; `last_non_files_focus` tracks latest Workspace/Main/Logs focus, initialized Workspace.
- `App::dispatch_action(action_id, flags, now_ms)`: enablement (`palette_action_enabled`) -> error status `action disabled: <reason>` -> target.clean opens `ConfirmKind::Clean` and closes palette -> otherwise `execute_action`. `execute_action` is the sole post-confirm executor; `confirm_accept` Clean checks current parent target/enablement then calls `execute_action("target.clean")`. Palette/footer/Details/Logs/tree/key all call `dispatch_action`; tree action rows call `set_selection`/`focus_pane(Workspace)` before dispatch.
- Normal direct key map (when no modal/filter/edit/help/palette):
  - `b/t/p/c` -> `target.build/test/clean`; `r` -> `task.run` if selection is Task else `target.run` (other selection errors via enablement); `x` -> `execution.cancel`; `?` -> `help.show`; `z` -> `view.toggle_zoom`; `h` -> `view.toggle_pane_collapse`; `Ctrl-E` -> `view.toggle_edit`; `Ctrl-R`/`F5` -> `view.refresh`; `:`/`Ctrl-P` opens/closes palette (palette entry not an ActionDef); `q` quit with unsaved guard; `Esc` precedence; `Tab`/`BackTab` focus cycle; `Enter`/`Space` context activation;
  - Files: `n/N/F2/Delete/e/a` -> files actions (`files.filter` via `/`); Main: `w` -> `main.toggle_wrap`, `e` -> `main.edit`; Workspace/Main `/` -> `view.filter`; Logs: `f/w/l/g/G` -> logs actions, `x` -> execution.cancel; navigation keys remain non-action.
  - Any bare key with CONTROL or ALT is ignored unless explicitly documented above. `Ctrl-B/Ctrl-T/Ctrl-L/Ctrl-H/Ctrl-Q` do nothing.
- `palette_action_enabled` includes `App.disabled` for all execution starts; `execution.cancel` is enabled exactly when `running.is_some()` (even if disabled); edit gate checks precede execution context as current, except disabled/action enablement is checked first in dispatch so disabled never opens unsaved prompt.

### Capability

- `TargetCapability::{Known(Vec<String>), Unknown}`.
- `main.rs`: `pub(crate) fn target_capabilities(flags: &Flags) -> Result<HashMap<String, TargetCapability>, String>` loads config once (`load_config`) and builds map via `target_verb_names` per configured target; `Ok(verbs)` -> `Known`, missing/error -> `Unknown`. Internal helper does not add a query command/schema shape.
- `App::capabilities` is the sole `target_verb_enabled` source: for targets, `Known(verbs)` checks membership; missing/`Unknown` -> `Err("target capability unknown (describe unavailable)")`. `DescribeInfo.verbs` is display-only; a successful selected `describe` with `verbs` updates `capabilities[target]` to `Known`, omitted/Err leaves/sets `Unknown`.
- Startup and refresh call batch hydration once; refresh atomically replaces map. Explicit selection/refresh that encounters `Unknown`/cached `Err` retries `describe` once for that target; draw never retries. `outline.expand_all` leaves map valid for all targets.
- Tree row shows `(disabled)`; action bar buttons dim; palette/footer/Enter/click/shortcut all report `action disabled: target capability unknown (describe unavailable)`.

### Layout/focus/fallback

- `layout_areas` returns both `panes` arrays with no overlapping non-zero rects; rail branch uses a single right-region helper clearing Main/Logs before assigning zoom/collapsed/normal rects.
- Non-Ide: `PaneId::Files` is focusable; Tab order Workspace -> Files -> Main -> Logs. When focus Files: `layout_areas` returns `LayoutMode::Single` with only Files rect body; otherwise Compact (`w>=64`) or Stacked (`w<64 && body_h>=12`) or Single with focused pane. Single title index `[n/4]`: Workspace=1, Files=2, Main=3, Logs=4.
- `normalize_focus`: in fallback keep Files; in Ide zoomed sibling rules unchanged. `focus_pane` preserves retained `PanelState.zoomed` on fallback navigation; clears same-region zoom only in Ide. Retained collapse/zoom do not affect fallback rendering or key interception; returning to Ide restores them.
- `frame_pane` registers/hides collapse/zoom buttons only when `layout.mode == LayoutMode::Ide`; `handle_key` collapse intercept only in Ide; no stub/ExpandStub rendered in fallback.
- Fallback footer includes required clickable `Files`/`Back` hint (`view.focus_files`); palette always includes `Focus Files`; footer renderer priority preserves the hint in 80x24 and compact widths.
- Tiny no-popup Help/Palette: when `popup_geometry(area)` is None, render one fallback line in footer_hints (or header last row when no footer): current Help row / selected Palette row; Up/Down change scroll/selection, Esc closes, Enter activates; no mouse popup hits. `40x10` remains a popup and uses existing popup path.

### Modals/prompts

- `App.prompt_error: Option<String>`; prompt submit errors set sanitized error and keep prompt open; popup renders prompt rows and a separate `error: <sanitized>` row (reserved when present); footer/header fallback renders error if present; typing/Backspace/Ctrl-U/Esc/Ctrl-C clears it. NewFile submit uses `FsRoot::path_exists_strict` (see below); NewFolder/Rename validation/existence errors use the same prompt-error path.
- `FsRoot::path_exists_strict(rel) -> Result<bool>` in core: `Ok(true)` exists; `Ok(false)` only exact `ENOENT`; other errors Err. NewFile prompt shows `file already exists` for true, `cannot check file: <reason>` for Err, draft only on false.
- Unsaved modal: `App` records `confirm_save_hit`/`confirm_discard_hit`/`confirm_cancel_hit`, all cleared at start of each draw (alongside existing cancel/ok) and only populated for Unsaved; Delete/Clean use `confirm_cancel_hit`/`confirm_ok_hit` only. Labels/widths: full `[ Save ]  [ Discard ]  [ Cancel ]` >=33 inner cols; compact `[Save] [Discard] [Cancel]` at 25-32 (single spaces, 25 cols); <25 one-line text hint no mouse rects. Prompt line `unsaved changes: s/Enter save, d discard, Esc cancel`; footer hints include `s/Enter save`, `d discard`, `Esc cancel`.
- Delete prompt `delete <rel><warning>? Y/Enter confirm, N/Esc cancel`; Clean prompt `Clean <selector>? Y/Enter confirm, N/Esc cancel`. Confirm keys: Delete/Clean Y/y/Enter confirm, N/n/Esc cancel; Unsaved s/Enter save, d discard, Esc cancel, Y/N ignored; all reject CONTROL/ALT except global Ctrl-C; Ctrl-Z ignored in Confirm/Prompt.
- Unsaved save failure sets prompt-visible modal error text inside modal (same reserved error row) and keeps modal/buffer open; tests assert rendered text.

### Execution/streams

- `StreamSource`/`StreamEvent` in `tui_exec.rs`: `enum StreamEvent { Data(Vec<u8>), Eof, Pending, Err(io::Error) }`; `trait StreamSource { fn poll_read(&mut self, timeout: Duration) -> io::Result<StreamEvent>; }`; production `FdStreamSource<R: Read + AsRawFd>` preserves current `libc::poll`+`read` behavior; test `ScriptedStreamSource` yields scripted events. `read_bounded_lines` takes `&mut S`, sends buffered final data once on EOF or error, clears buffer after EOF send.
- Worker wait pure helper: `poll_stream_rx(rx: &Receiver<StreamLine>, rx_closed: bool, timeout: Duration) -> StreamPoll` (`Item(StreamLine)`, `Idle`, `Disconnected`); if `rx_closed` or disconnected while child not done returns `Idle` and production sleeps 20 ms; `#[cfg(test)]` atomic `IDLE_WAIT_COUNT` incremented on that path and test resets/reads in-process.
- Force cancel: `RunningJob.rx: Option<Receiver<UiEvent>>`; `CancelAction::Force` order: call `abort_active_child()`, take/drop receiver, then `handle.join()`, set status/return. All `RunningJob` test constructors updated to `Some(rx)`.
- `run()` invokes `abort_active_child()` on both panic `Err(_)` and `Ok(Err(error))` paths. Debug hook `POLYORCH_TUI_TEST_DRAW_ERROR_AFTER_START` is `cfg!(debug_assertions)`-gated and triggers a draw error after first running job for PTY cleanup test. Add equivalent test for poll/synthetic error cleanup via unit seam. Fullscreen execution gate: `palette_action_enabled`/`request_execution`/`start_execution`/`spawn_execution`/`confirm_accept` all reject start when `App.disabled = Some(reason)` with `action disabled: <reason>`; cancel only if running.
- PTY tests assert only observable output/exit/terminal restoration; precise EOF/read-error/early-close/force-cancel tests are in-process units.

### Editing/preview

- `EditSession::open`: `validate_rel`/protected check, `stat_strict` first, reject `mode & 0o222 == 0` with `"file is read-only"`, then bounded read/UTF-8/EOL checks as today.
- `insert_char(&mut self, ch: char) -> Result<(), &'static str>`, `insert_newline(&mut self) -> Result<(), &'static str>`, `insert_tab(&mut self) -> Result<(), &'static str>`, all snapshot once per undo group; reject if serialized bytes (`text().len()` using original EOL) would exceed `EDIT_LIMIT_BYTES` with `Err("file exceeds edit limit")` and leave state unchanged.
- Undo: `UndoEntry { lines, cursor_row, cursor_col }`; consecutive printable `insert_char` share one block until cursor move/newline/backspace/delete/Tab/undo/redo; insert_newline/Tab/backspace/delete each snapshot new block; undo/redo restore cursor and content.
- Clean non-new `save_current_edit` returns status `no changes` without reading/writing/writing `original_bytes`; clean new draft still first-saves/creates.
- Preview: `FilePreview.lines` strips one trailing `\r` from each `\n` split line for display only; bytes/truncated/binary/invalid_utf8 unchanged.
- Edit geometry: define `main_text_width(app: &App, inner: Rect) -> (usize, bool)` (width, reserve_scrollbar) used by `edit_render_lines`, `ensure_edit_cursor_visible`, `edit_total_rows`/`edit_cursor_visual_for`, `main_geometry`, `scroll_main_by`, `main_end`, `apply_scrollbar_top`, and draw; full-width pass then `width-1` if rows overflow and `inner.width >= 2`; scrollbar drawn in reserved column; Edit mouse path returns before scrollbar hit so no drag, wheel scrolls. `edit_render_lines` synthesizes a blank cursor row when cursor visual row equals rows.len().

### Files/security/durability

- `FileRow.read_only: bool` (from `StrictDirEntry.mode & 0o222 == 0`); `[ro]` rendered for `is_protected_path(rel) || row.read_only`. `FileTree::is_read_only(rel) -> Result<bool,String>` uses `stat_strict` for `main.edit`. Enablement order is exact: `can_edit` (edit gate) first, then protected path, then read-only mode. Edit gate off reports `editing is off (Ctrl-E)`; when edit gate is on, protected paths report `protected state directory is read-only` before ordinary read-only files report `file is read-only`. The action layer prefixes each with `action disabled: `. `files.edit`/`main.edit` route through the same dispatch path; `EditSession::open` repeats protected/read-only checks as the final guard.
- Protected scan: `const MAX_PROTECTED_SCAN_ENTRIES: usize = 100_000; const MAX_PROTECTED_SCAN_DEPTH: usize = 64;` internal `ScanLimits { max_entries, max_depth, max_per_dir }` with production limits `FILE_ENTRY_LIMIT` per dir. `contains_protected_descendant(rel)` uses `read_dir_strict(rel, limits.max_per_dir.min(remaining))`: if `listing.truncated` -> `Err("directory listing truncated; refusing recursive mutation")`; any non-UTF-8 entry -> `Err("directory contains non-UTF-8 entries; refusing recursive mutation")`; decrement remaining per entry; if remaining==0 -> `Err("directory exceeds protected-state scan entry budget; refusing recursive mutation")`; depth >= max_depth -> `Err("directory exceeds protected-state scan depth; refusing recursive mutation")`. Private helper accepts limits for tests; production constants asserted.
- `FileTree::rename/delete` `stat_strict(rel)` current kind; rejects Symlink/Other/Error/Truncated and dir/file mismatch with `"file is not a regular file"` ("cannot edit a directory" for dir edit as existing). F2/Delete/F2 keys via `dispatch_action`; protected F2/Delete enabled error before prompt.
- `outline_click` all focus paths use `focus_pane(Workspace)`; global Esc order: focused pane filter first (`focus==Files` clears files filter; otherwise workspace filter if non-empty), then status/Main back/status clear.
- `sanitize_terminal_text` escape set adds exact ranges listed in R10; width computed on sanitized text remains unchanged for allowed chars.
- `WriteOutcome`/fsync: see R10; `create_file_exclusive` writes/fchmod/syncs temp-final file, only unlinks on `Err` (pre-commit), returns `Ok(Synced|DurabilityUnsupported|DurabilityUnconfirmed)` after commit; `write_file_exact_mode` writes temp/fchmod/sync_all/rename, only unlinks temp on pre-commit Err, maps parent fsync outcome; no error after commit. Linux parent fsync uses `libc::fsync`; `EINVAL|ENOTSUP|EOPNOTSUPP` -> `DurabilityUnsupported`; other fsync errors -> `DurabilityUnconfirmed`; non-Linux -> `DurabilityUnsupported` (documented). `EditSession::save -> Result<WriteOutcome, String>` updates `original_bytes`, `dirty=false`, new-file rel/parent/name transition for all Ok outcomes. `save_current_edit` status: Synced `saved <rel>`, Unsupported `saved <rel> (durability best-effort)`, Unconfirmed `saved <rel> (durability unconfirmed)`. Test-only thread-local parent-sync override + call counter in `fs.rs`; tests reset it. `rename/delete/mkdir` fsync scope, metadata/xattr/hardlink, concurrent-writer, crash boundary documented; SIGQUIT restore remains documented limitation.

### Docs/evidence

- `polyorch.sh` TUI `-h` and `scripts/check-entry.sh` required strings (exact grep substrings): `Actions group`, `Details action bar`, `Logs action bar`, `Clear l`, `default-visible dot directories`, `Files/Back`. `crates/polyorch-cli/tests/tui_view.rs` reads `polyorch.sh` and asserts those exact substrings plus updated docs markers. Red gate step is `bash scripts/check-entry.sh` (not only `--self-test`); update `--self-test` fixture only if needed to remain green.
- Orca: `orca_file_link_guard_from_vars(lookup: impl FnMut(&str) -> bool) -> bool`; production `orca_file_link_guard_from_env()` uses `|k| std::env::var_os(k).is_some()` (empty presence semantics preserved); six exact env names; tests inject lookup for each/empty; existing tests set `app.orca_file_link_guard` explicitly and do not read host env; assert Preview and Edit titles include guard; docs state one-cell blank guard whose layout accounts for it; marker lists exact six in cli/tutorials/evidence/D86 annotation; real Orca GUI acceptance listed open in evidence/README/DESIGN.
- Selector prose scope: change only TUI execution descriptions in `docs/derived/cli.md` TUI section (`:120`), `docs/plans/tui-ide-layout/DESIGN.md:533`, `docs/governance/tui-ide-layout-evidence.md:53`, and D93 text to `` `target:<id>` with verb `<verb>` ``; never alter CLI/config selector grammar docs (`docs/derived/cli.md:26,337`, `docs/tutorials.md:27`, `docs/derived/adapters.md:50`).
- D92 clarification exact sentence appended under D93: `D92 item 3's "no schema change is implied" referred to no config/lock schema change; the query schema later gained the additive optional verbs field and fixture/golden were updated.`
- Negative-proof exact checks: `git diff --quiet 59b446c..HEAD -- Cargo.toml Cargo.lock` (rc 0); `test "$(git diff 59b446c..HEAD -- '*.rs' | grep '^+' | grep -c '#\[ignore\]' || true)" -eq 0`. Historical `tui-ide-layout-evidence.md:142` annotated as corrected; new evidence records the correction.
- `docs/governance/tui-hardening-evidence.md` contains acceptance matrix R1-R12 + all 16 walkthrough rulings → test names → exact commands → negative proofs → gate results; real Orca GUI acceptance remains explicitly open.

## Open Items (Not Adjudication Gaps)

- Real Orca GUI acceptance remains open and is not automated; automated coverage is injectable env detection plus rendered Preview/Edit title guard tests.
- Metadata/ownership/xattr/hardlink preservation, concurrent-writer window (check-before-replace, no OS CAS), parent-directory fsync scope (replace/create only; not rename/delete/mkdir), crash-durability boundaries, and SIGQUIT terminal restoration remain documented limitations.
- Broader App/render module split beyond `tui_action.rs`/`tui_terminal.rs`/moved tests is deferred to v2.
