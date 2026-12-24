# TUI Hardening Design and Adjudications

> **Status: adjudicated by delegated ruling on 2026-12-24; implementation not
> started.** Decisions are recorded as D93 in `.agents/memorys/decisions.md` and
> implemented by [`./PLAN.md`](./PLAN.md). D80/D81/D82/D86-D92 remain the
> implemented TUI baseline; this document fixes conflicts and defects found by the
> five-role review of HEAD `47efdbe`.

## Scope

In scope: the full-screen TUI implementation, tests, help/docs, wrapper help,
and evidence ledger under `crates/polyorch-cli/src/tui*.rs`,
`crates/polyorch-cli/tests/tui_*.rs`, `polyorch.sh`, `scripts/check-entry.sh`,
`docs/derived/cli.md`, `docs/tutorials.md`, and the TUI plan/evidence documents.

Out of scope: new features deferred by design (tabs/multi-buffer, search/replace,
syntax highlighting/formatting, copy/move/paste, trash/delete undo, external
`$EDITOR`, conflict reload/compare UI, run history, persisted layout/keymap
customization, file/target quick-open picker, plugin/IDE surfaces). No config or
lock schema change; no new dependency; no push/public release/remote CI claim.
The query schema keeps its additive optional `verbs` field and does not change
shape in this plan.

## Evidence Basis

The rulings below merge the 2026-12-24 five-role review (correctness, architecture,
UX/accessibility, security boundary, evidence/devil's advocate) with these
primary-source observations checked 2026-12-24:

- VS Code Custom Layout (`microsoft/vscode-docs` `docs/configure/custom-layout.md`):
  title-bar visibility controls, maximize-panel control, configurable but optional
  layout customization.
- lazygit `docs/Config.md` / `docs/keybindings/Keybindings_en.md`: configurable
  side panels/keybindings, focused side-panel expansion, mouse-capture warning.
- Yazi `docs/configuration/yazi/` / `docs/quick-start`: panel ratios, hidden-file
  visibility, yank/paste, search/filter, tabs, preview scrolling.
- Helix `docs/pickers.html` / `docs/keymap.html`: fuzzy pickers, file picker,
  window splits, undo checkpoints.
- Neovim `doc/user/editing`: external-change warnings and `:checktime`/`autoread`.
- k9s `README.md`: fullscreen logs/YAML/details, log wrap, command/alias navigation.
- Ratatui `concepts/application-patterns/component-architecture`: co-located
  component state/event/render as a reference point; PolyOrch keeps its thin
  central App and splits by responsibility rather than adopting a framework.

## Adjudications (D93)

| # | Decision | Ruling |
|---|---|---|
| R1 | Scope and priority | Fix correctness, safety, UX, and evidence gaps before new features. Keep the fixed semantic IDE shell, thin frontend, default read-only/edit gate, no new dependencies, no config/lock schema changes. Defer the v2 features listed in Scope. |
| R2 | Action and verb engine | Extract one action registry and one dispatch path shared by keys, palette, footer, Details/Logs action bars, and tree action rows. One target-verb descriptor owns verb/action id/shortcut/disabled reason. Direct key, palette, footer, action-bar, and tree errors all use `action disabled: <reason>`. |
| R3 | Clean confirmation | Every Clean entry point, including direct `c`, uses the existing two-step `ConfirmKind::Clean` confirmation. Confirming executes without a second confirmation prompt; changing selection invalidates it as today. |
| R4 | Modifier and modal discipline | Bare single-key commands fire only without CONTROL/ALT. Explicit Ctrl shortcuts are the only Ctrl handlers: Ctrl-C, Ctrl-Z, Ctrl-E, Ctrl-P, Ctrl-R (and Ctrl-U in prompts/filters). Confirm/Prompt reject undocumented Ctrl/Alt variants and ignore Ctrl-Z. |
| R5 | Target capability | Target capability is tri-state: `Known(Vec<String>)` or `Unknown`. Missing/error/omitted capability fails closed with `action disabled: target capability unknown (describe unavailable)`; selected and expanded/Actions targets are hydrated on selection, refresh, and expand-all. No fail-open execution. |
| R6 | Layout and fallback | Keep Ide breakpoints/ratios. Fix overlapping rects when both sidebar panes collapse and the right region zooms. Fallback Compact/Stacked/Single adds Files as the fourth focusable full-body view (`Tab` cycles Workspace, Files, Main, Logs; focusing Files in fallback renders Files full body). Raise Stacked to `body_h >= 12`; fallback hides/ignores collapse/zoom title buttons and retained collapse state does not swallow Enter/Space. Help/Palette render in footer/header when a popup does not fit. |
| R7 | Prompt and Unsaved modals | Prompt validation errors stay visible in the open prompt and clear on typing/retry/Esc. Unsaved changes render three explicit buttons `[Save] [Discard] [Cancel]`: `s`/`Enter` save, `d` discard, `Esc`/Ctrl-C cancel, and all three are mouse-clickable. Delete/Clean keep `[Cancel] [Confirm]` with Y/Enter confirm and N/Esc cancel. |
| R8 | Execution and streams | Emit an unterminated final child line once; no busy-spin when child pipes close early; force-cancel must not deadlock joining a worker blocked on the bounded UI channel; every non-normal exit path (draw/poll error included) aborts the active child group; fullscreen execution paths re-check the disabled gate. |
| R9 | Editing | Enforce `EDIT_LIMIT_BYTES` during insert/newline; refuse editing files with no write bits (`mode & 0o222 == 0`) as read-only; group consecutive printable insertions into one undo block with cursor restore, keep Tab as one undo step, and skip rewriting a clean file; render CRLF preview lines without literal `\r`; make the exact-width end cursor visible; reserve a scrollbar column in Edit (wheel scroll only). Document metadata/xattr/hardlink and crash-durability boundaries; fsync the parent directory after strict replace/create. |
| R10 | Files and security | Protected-descendant scan fails closed on non-UTF-8 entries and enforces global entry/depth budgets; rename/delete determine current kind with `stat_strict`; F2/Delete use the same row-kind/protected gate as palette/footer; outline mouse clicks use `focus_pane` bookkeeping; Esc clears the focused filter first; sanitizer escapes additional invisible format characters (U+00AD, U+180E, U+2060, U+FFF9-FFFB, variation selectors). Defer SIGQUIT restore as a documented limitation. |
| R11 | Docs and evidence | Sync DESIGN/PLAN statuses and mark superseded D86 sections; update `polyorch.sh tui -h` and marker gates for D89-D92; correct Orca claims (`U+2800` occupies one cell, Edit title is guarded, exact marker names) and make env detection injectable for tests; fix the evidence `#[ignore]` negative proof; describe execution as `target:<id>` + verb rather than literal `target:<id>#<verb>`; clarify D92's query-schema wording. Real Orca GUI acceptance remains an open item. |
| R12 | Structure | Extract `tui_action.rs` (action/verb descriptor) and `tui_terminal.rs` (terminal/session/panic/signal/suspend); move inline fullscreen tests to `tui_fullscreen/tests.rs` without behavior change. Leave broader App/render split for v2. |

## Exact Behavioral Contracts

### Actions and verbs

- `tui_action.rs` defines `ActionDef`, `ACTIONS`, `TargetVerbDef`,
  `TARGET_VERBS`, `action_def`, `target_action_verb`,
  `target_unsupported_verb_reason`, and `TARGET_ACTION_IDS` derived from
  `TARGET_VERBS`. `main.rs` and `tui_exec.rs` may keep their CLI verb strings,
  but target action ids/shortcuts/reasons come only from this module.
- `App::dispatch_action(action_id, flags, now_ms)` is the single guarded entry:
  running/context/selection/capability/edit-gate checks -> status
  `action disabled: <reason>` on failure -> Clean opens confirmation otherwise
  execute. `App::execute_action(...)` is the post-confirmation executor.
- Direct key `c` on a target opens `ConfirmKind::Clean` and starts nothing.
  Palette, footer, Details action bar, and tree action row share the same path.
- Normal bare keys reject CONTROL/ALT; `Ctrl-B`, `Ctrl-T`, `Ctrl-L`, `Ctrl-H`,
  `Ctrl-Q` have no command effect (ignored, not quit/build/clear/fold).
  Explicit Ctrl commands keep their documented meanings. Confirm/Prompt keys
  reject CTRL/ALT except global Ctrl-C cancellation and Prompt Ctrl-U clear;
  Ctrl-Z in Confirm/Prompt is ignored.

### Capability

- `TargetCapability::{Known(Vec<String>), Unknown}` is derived from `describe`.
  Missing cache, failed describe, or absent `verbs` -> `Unknown`.
- `target_verb_enabled` checks Known; Unknown returns
  `target capability unknown (describe unavailable)` for every target verb.
  Tree `Actions` rows show `(disabled)`, action-bar buttons are dim/disabled,
  palette/footer/Enter/click/shortcut all report
  `action disabled: target capability unknown (describe unavailable)`.
- `apply_refresh` re-hydrates selected plus expanded/`Actions`-expanded target
  keys after clearing details; `outline.expand_all` hydrates all target keys.
- Existing `Some(verbs)` behavior is unchanged; unsupported verbs use
  `adapter does not support verb \`<verb>\``.

### Layout and focus

- `layout_areas` produces non-overlapping non-zero pane rects for every visible
  pane. With both sidebar panes collapsed and Main or Logs zoomed, only the
  zoomed right pane has a rect plus the 1-column rail.
- Fallback modes (Compact/Stacked/Single): four focusable views in Tab order
  Workspace -> Files -> Main -> Logs. When focus is Files, the layout renders
  Files full-body as a Single-like view; Tab/Enter/Esc return to normal
  behavior. When focus is not Files, Compact/Stacked keep their existing
  three-pane layout. Single-mode title index is `[n/4]`.
- Stacked requires `body_h >= 12`; smaller bodies use Single.
- Fallback does not render or register pane title collapse/zoom buttons;
  retained `PanelState.collapsed`/`zoomed` is ignored for key interception and
  becomes active again on return to Ide.
- Tiny Help/Palette without popup geometry renders in the footer/header
  fallback row and keeps keyboard controls active.

### Modals

- `FilePrompt` validation errors set `prompt_error`; the open popup renders the
  sanitized error below the prompt (and footer fallback when no popup fits).
  Typing, Backspace, Ctrl-U, or Esc clears `prompt_error`.
- Unsaved confirm draws `[ Save ]  [ Discard ]  [ Cancel ]`; popup hit rects are
  stored for each button. Keys: `s`/`Enter` save, `d` discard, `Esc`/Ctrl-C
  cancel. Delete/Clean draw `[ Cancel ]  [ Confirm ]` and accept Y/Enter/N/Esc
  without Ctrl/Alt variants.
- Confirm key handling rejects CTRL/ALT variants other than global Ctrl-C.

### Execution and cancellation

- `read_bounded_lines` emits buffered unterminated data once on EOF or error.
- When child stdout/stderr pipes are closed while the child still runs, the
  worker waits with a bounded sleep/timeout instead of spinning on
  `Disconnected`.
- Force cancellation drops/drains the UI receiver before joining the worker so
  a blocked `EventWriter::send_line` cannot deadlock the UI.
- `run()` aborts the active child group on every error/panic exit, including
  draw/poll errors. Fullscreen execution enablement checks `App.disabled` and
  returns `action disabled: <reason>` when execution is disabled.

### Editor and preview

- `EditSession::open` stats first and rejects a file with no write bits
  (`mode & 0o222 == 0`) as `file is read-only`.
- `insert_char`/`insert_newline` return `Result<(), &'static str>` and reject
  growth beyond `EDIT_LIMIT_BYTES` with `file exceeds edit limit`; callers set
  status error and keep the buffer unchanged. `insert_tab` inserts two spaces
  with one snapshot.
- Undo entries store lines plus cursor position; consecutive printable
  insertions form one undo block until cursor movement/newline/delete/Tab/
  undo/redo. Ctrl-Z restores cursor; redo does too. Tab is one undo step.
- `save_current_edit` returns status `no changes` without writing when the
  session is clean and not new.
- `FileTree::preview` strips a trailing `\r` from each split line for display
  (bytes/truncated/size unchanged). Exact-width line-end cursor has a rendered
  row; Edit reserves the last column for the scrollbar when overflowing and
  supports wheel scrolling only.

### Files and security

- `contains_protected_descendant` returns an error (fail-closed) on non-UTF-8
  entries and after exceeding `MAX_PROTECTED_SCAN_ENTRIES` (100,000) or
  `MAX_PROTECTED_SCAN_DEPTH` (64); error text names the refusal reason.
- `FileTree::rename`/`delete` stat the current leaf with `stat_strict` and
  reject symlink/other/non-regular kinds; F2/Delete reuse the same enablement
  helper as `files.rename`/`files.delete`.
- `outline_click` uses `focus_pane(PaneId::Workspace)` everywhere; Esc clears
  the focused navigator filter first.
- `sanitize_terminal_text` also escapes U+00AD, U+180E, U+2060,
  U+FFF9-FFFB, U+FE00-FE0F, and U+E0100-E01EF.
- `write_file_exact_mode` and `create_file_exclusive` fsync the parent directory
  after the final operation. Metadata/xattrs/hardlinks and concurrent-writer
  windows remain documented limitations.

### Docs/evidence

- `polyorch.sh tui -h` includes target `Actions` group, Details/Logs action
  bars, Logs `l/g/G`, and default-visible dot directories; `check-entry.sh` and
  `tui_view.rs` markers pin those terms.
- Existing DESIGN/PLAN headers and superseded D86 sections are corrected or
  marked historical; Orca docs say blank braille guard occupies one cell and
  layout accounts for it; marker list includes all six env names; Orca detection
  is tested through an injectable lookup closure without mutating process env.
- Evidence negative-proof command checks that no new `#[ignore]` exists with a
  correct shell predicate; new proofs are recorded after execution.
- Selector prose uses `` `target:<id>` with verb `<verb>` `` (not literal
  `target:<id>#<verb>`).
