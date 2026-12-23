# D81 TUI Usability, Mouse, and Unified Workspace Outline Plan

> **Status: completed (20/20 steps); adjudicated and revised after three fresh-context
> panel review rounds.** Evidence: [`../../governance/d81-tui-evidence.md`](../../governance/d81-tui-evidence.md).
> Scope was chosen by the user on 2026-12-23: implement P0 + P1, then adjudicate the four
> P2 candidates one by one; all four were ruled into the initial implementation (see
> Adjudication Summary).
>
> **For agentic workers:** REQUIRED SUB-SKILL: use `executing-plans` (inline) or
> `parallel-subagent-delivery` task by task; each task starts with failing tests and
> ends with fmt/clippy/targeted tests and a DCO commit.

**Goal:** Upgrade the D80 full-screen TUI to a mouse + keyboard workbench: safe mouse
capture with automatic/manual keyboard fallback, responsive layout, persistent status
and key hints, draggable scrollbars, a unified Workspace Outline covering Targets and
Tasks with expandable `Needs`/`Used by` reference rows, a lightweight Action Palette,
display-width-aware log wrapping with drift-free follow/pause, scrollable details,
filter/refresh/feedback/help/suspend-resume -- while staying a thin frontend over the
existing query/CLI engine.

**Architecture:** Extend `crates/polyorch-cli/src/tui_fullscreen.rs` plus
`main.rs` flags, `tui_exec.rs` flag tests, integration tests, docs and evidence.
`WorkspaceModel` is built from `query_data("list")` and `query_data("graph")` with
stable keys `(NodeKind, id)`; `describe` is loaded lazily per selected node with a
cache and per-node sanitized error events. A reverse direct-edge index from graph
edges supplies `Used by`. `TerminalSession` gains mouse lifecycle, capture-failure
degradation, panic/restore/suspend sequences. Rendering is pure over `App` plus saved
`LayoutAreas`/hit rects; `LogBuffer` owns typed entries, display-width wrapping, an
incremental wrapped-row cache and a stable paused anchor. An action registry feeds the
Action Palette and help/hints.

**Tech stack:** Rust 2021/MSRV 1.85, existing `ratatui 0.29`/`crossterm 0.28.1` (no new
UI dependency unless display-width wrapping requires direct `unicode-width` already in
the locked graph; verify license manifest), existing query/exec seams, Linux PTY tests
with fixed 100x30 winsize and deterministic SGR mouse sequences.

**Spec:** `.agents/memorys/decisions.md` D80/D81, this plan, existing D80 evidence and
`docs/derived/cli.md` / `docs/tutorials.md` TUI contract.

## Adjudication Summary (user-adjudicated one by one, 2026-12-23)

| # | Decision | Ruling | Key note |
|---|---|---|---|
| 1 | Targets dependency presentation | **B** | VS Code CMake-style outline: top-level flat Targets/Tasks nodes with expandable `Needs` and `Used by` reference children; no forced single-parent tree; multi-dependency edges preserved as repeated reference rows. |
| 2 | Task selection/execution | **D** | Tasks are first-class in the initial implementation: unified Workspace Outline with `Targets (N)` and `Tasks (M)` sections; target keys `b/t/p/r/c`, task run via `r`; no deferral, no separate Tasks tab. |
| 3 | Scrollbar and mouse drag | **B** | Visible 1-column scrollbars when overflowing + thumb drag + track-click jump + wheel/keyboard; `--no-mouse` disables capture/drag but keeps keyboard and indicator. |
| 4 | Action Palette | **B** | Lightweight context-aware searchable action palette (`Ctrl-P` / `:`), keyboard + mouse, disabled reasons, clean confirmation; no quit entry, no arbitrary shell/parameters/full command center. |

No adjudication was skipped. Rejected alternatives: forced single-parent dependency
tree (1-C), mixed flat target/task list (2-B), non-interactive scrollbar indicator
(3-C), full command center with object search/parameters (4-C). No P2 item is left open.

## Round-1 Panel Review Disposition (2026-12-23)

Four read-only roles (Correctness, Evidence/Devil's Advocate, UX/Security/Operations,
Testing/Docs/Contract) returned 3 Blocking, 20 High, 17 Medium, 3 Low findings. The plan
was revised to resolve all Blocking/High and the applicable Medium/Low findings:
reverse-edge graph normalization and direct-vs-transitive semantics; canonical
`(kind,id)` identity; lazy describe/cache and atomic refresh; exact mouse capture
sequences/ordering and failure failpoint; controlled SIGTSTP/SIGCONT suspend-resume;
explicit modal precedence and Ctrl-C/q/modal key ownership; palette input semantics,
no-quit + clean confirmation; display-width wrapping, anchored drift-free follow and
incremental wrapped-row cache; numeric layout breakpoints; exact scrollbar/hit-test
geometry and click-through suppression; help/status lifetime/copy-paste/no-color
contracts; existing-test update list; concrete task steps/tests/commands and B1-B9
named evidence plus expanded planted-mutation proofs. Round-2 fresh-context panel
reviews this revision. Round-2 fresh-context four-role panel still reported 2
Blocking (suspend under orphaned PTY pgrp; restore order mismatch), 6 High, and
Medium/Low items; all were incorporated in this revision: controlled suspend now
refuses while running and uses `SIGSTOP` after restoring terminal (works in orphaned
PTY groups) with handlers kept installed so pending termination survives; restore
order harmonized across normal/panic/suspend and `--no-mouse` panic omits mouse bytes;
Details `dependents` comes from direct reverse model index (not `describe`); footer
hints right-pin/elide mouse label; palette popup geometry/filter/matching/clean-confirm
bound to node/close-before-dispatch; filter-mode mouse behavior; logs scrollbar updates
follow/anchor; bounded per-line wrap layout (no per-visual-row strings); deterministic
scrollbar rounding/drag invalidation; sorted reference rows/raw representative; exact
negative-proof split; docs stale-wording check and budget additions >500 B; exact
existing-test update names.
Round-3 fresh-context verification (3 roles) reported 0 Blocking and remaining High
items: popup shared geometry `Option`/saturating inner sizes on tiny terminals; footer
token-fit builder with full/compact/omitted mouse label and priority tokens (no
overflow at 100x30/60x18/40x10); scrollbar thumb-top↔offset stable direction assertion
plus quantization bound; single-defect 55-proof list; exact existing-test names; B3
detail/graph-failure evidence; Help popup geometry; filter-mode click semantics;
clean-confirm same-row vs different-row click precedence; global acceptance of
`--no-mouse`/`--no-color` clarified. All are incorporated in this revision.
Final docs/evidence validation also fixed the `scripts/ci/check-doc-examples.py` path,
split the negative-proof list into 55 exact named single-defect entries, added
`force_deadline_renders_notice_before_exit` to B4 and
`suspend_reenter_failure_reports_error_and_exits_one` to B1,
`scrollbar_drag_cancel_on_geometry_changes` to B6, expanded the stale-wording test to
the actual stale variants/files, and aligned Task 6 budget trim targets with §8
(`status.md <=7900 B`, `AGENTS.md <=16350 B`).

## Global Constraints

- Work on branch `next`; no push/public release/remote CI claim; commits DCO-signed and
  C9-shaped. All repo artifacts English (C4); chat Chinese.
- Keep the TUI a thin frontend: reuse `query_data`, `tui_exec::run_with_mode`/Engine,
  CLI scheduler and child-owned redaction/cleanup. No duplicate scheduler, credentials,
  or execution path; no arbitrary shell/script inputs in palette/filter.
- Gate precedence remains `dry-run` -> `CI` -> `TERM unavailable or dumb` -> `non-TTY`;
  full-screen only when enabled and not `--plain`. `--plain`/disabled paths keep D80
  line behavior, never emit mouse/alternate-screen sequences, never write workspace
  state. `--no-mouse`/`--no-color` are accepted globally by CLI parsing but affect the
  TUI only (line/CLI output is unchanged/no-op), and are never forwarded to child
  processes (same as `--plain`).
- Full-screen-only features (mouse, Workspace Outline expansion/references, Tasks
  execution via `r`, filter, palette, scrollbars, suspend/resume) stay absent from
  `--plain`/non-TTY line mode; line mode's existing target/task commands/queries remain
  unchanged and docs must describe that split truthfully.
- Preserve D80 lifecycle guarantees: single signal owner, Async-safe signal helper,
  External `StreamSignalMode`, cancel escalation/group sweep, bounded channel/logs,
  secret redaction in child, setsid-escape `shortcut:` limitation, no new `#[ignore]`.

## UI and Interaction Contract

### 1. Workspace Model and Data Loading

- Node key: `NodeKey { kind: NodeKind::Target | NodeKind::Task, id: String }`. Target
  and task ids may collide; never key by bare id. Selectors are `target:<id>` and
  `task:<id>`.
- Workspace snapshot on startup/refresh:
  - `query_data("list", None, flags)` gives target/task/env ids and counts.
  - `query_data("graph", None, flags)` gives nodes (`kind target|task`, bare `id`, raw
    `needs`) and edges (`from` selector, `to` raw config need). Build node list and
    `needs_raw` from graph/describe; do **not** call `describe` for every node during
    load/refresh.
  - `WorkspaceModel` stores nodes by `NodeKey`, section order (sorted ids as returned),
    and reverse direct-edge index `Used by` computed from graph `edges`:
    - normalize `target:<id>` and `target:<id>#<verb>` to `(Target, id)`;
    - normalize `task:<id>` to `(Task, id)`;
    - normalize `artifact:<target>/<artifact>` to producer `(Target, target)` if that
      target node exists; if the producer does not exist, keep the raw ref only in the
      source node's `Needs` (not in a node's `Used by`);
    - dedupe by `(source NodeKey -> target NodeKey)` for `Used by`; multiple raw needs
      from one source produce one dependent row whose representative `raw` is the source
      selector with `resolved = Some(source NodeKey)` and a stored `raw_refs: Vec<String>`
      (sorted lexical) used only in detail/status if needed; raw needs remain visible in
      the source's `Needs`;
    - `Used by` is **direct** graph-edge reverse dependency, not core `dependents`'
      transitive closure and not implicit native-task edges omitted by `graph`; docs/
      help state this clearly and CLI `dependents` remains the transitive query;
    - reference ordering: for each expanded node emit `Needs` group before `Used by`
      group; within `Needs` preserve describe/config array order deduped keeping first
      occurrence of identical raw; within `Used by` sort source nodes by section order
      (Targets before Tasks) then id lexical; graph edge input order never affects rows.
  - First load: `list` failure before entering terminal prints sanitized
    `error list: ...` to stderr, leaves terminal untouched, exits 1 (D80 behavior). If
    `graph` fails after `list`, enter TUI with nodes from `list`, empty `Used by`, append
    sanitized `error graph: ...` to Events and set error status; UI stays usable.
- Lazy details: `DetailsCache: HashMap<NodeKey, Result<DetailInfo, String>>`; selecting
  a node calls `query_data("describe", Some(selector), flags)` only on cache miss
  (startup/refresh clear cache and load only the selected node). Describe supplies
  `selector`, `kind`, `id`, `adapter`, `needs`, `platforms`, `platformSet` (absent
  optional fields `-`; task describe `describe task:<id>` has `kind: task`, absent
  adapter/platforms/platformSet show `-`). Details' `dependents:` line is **not** from
  `describe` (which emits no such field); it is rendered from the model's direct
  reverse index (same data as `Used by`), marked `(direct)` only in help/docs, and shows
  `-` when empty or when graph load failed (graph error event added). If describe fails:
  mark cached error, display adapter `?`, append one sanitized `error describe: ...`
  event; the error stays cached for that `NodeKey` until refresh clears the cache (re-
  selecting the same errored key does not retry); selecting another node calls describe
  only for that cache miss. `graph` raw needs are the fallback if describe lacks needs.
  Errors, filter query, palette query, reference raw text and confirm target strings are
  sanitized at render time; filter/palette input rejects control characters. Details
  lines: `selector`, `kind`, `adapter`, `needs`, `dependents`, `platforms`,
  `platformSet`.
- Refresh (`F5`/`Ctrl-R` in Normal mode only; no-op/status if running):
  - perform `list` then `graph` before swapping anything; if either fails, keep the old
    `WorkspaceModel` intact, append sanitized error to Events, set error status.
  - on success atomically swap model (and clear details cache), reconcile by `NodeKey`:
    preserve `ok`/`failed` node states for surviving keys (running refuses refresh;
    pruned running job key impossible), preserve selection if key survives else select
    nearest surviving visible node/first row, preserve filter query, focus, expansion
    keys for surviving nodes, log entries/follow/pause anchor/wrap flag; refresh executes
    only in Normal mode (palette actions close the palette before dispatching), so Help/
    Palette/Filter modals are never open during refresh. Selection restore: preserve a
    selected Node by `NodeKey`; preserve a selected section header by section; preserve a
    selected reference by `(from,group,raw)` if still present; otherwise select the first
    visible node (Targets before Tasks) or Targets header if none; clamp scroll.
  - refresh is read-only (`query_data` only): no `polyorch.lock`/.polyorch writes; PTY
    test asserts no state files created.
- Filter (`/`): matches top-level target/task nodes case-insensitively on `id`,
  selector (`target:<id>`/`task:<id>`) and kind (`target`/`task`); it does **not** match
  lazy-loaded adapter fields, so results never depend on prior selection history. Filter
  never hides reference children of an expanded visible node. Filter input printable
  chars append (including `q j k r b t p c / ? :`), Backspace deletes last UTF-8 char,
  Ctrl-U clears, live updates visible nodes/selection/counts; Up/Down move selection kept
  while input stays active. When filter is non-empty, section titles show
  `Targets (visible/total)`/`Tasks (visible/total)` (e.g. `Targets (1/5)`); when empty,
  `Targets (total)`/`Tasks (total)`. A section with zero visible nodes shows its header
  plus an inert `no matches` row; initial selection on query change moves to the first
  visible node row (Targets before Tasks) or the Targets section header if none. Enter
  applies query and returns Normal with filter still applied; Esc clears filter/selection
  resets to first visible node/header and returns Normal. Filter-mode mouse: left click on
  a visible outline region performs normal outline click semantics (node selects it,
  expander glyph toggles expansion/selects node, reference row jumps/resolves,
  display-only group no-op), focuses Targets, keeps current filter applied, then exits
  Filter to Normal; wheel over outline moves selection without exiting Filter; other
  pane clicks/wheel/drag/scrollbar clicks are consumed no-ops (never alter underlying
  panes); click outside layout ignored.

### 2. Workspace Outline Rows, Expansion, and Actions

- Visible outline row kinds (flattened from section states/expansion/filter):
  1. `SectionHeader(Targets|Tasks)` -- focusable, expandable; `Enter`/`Space`/`Right`
     toggles section, `Left` collapses; target actions `b/t/p/c` on a section row set
     status `no target selected` (preserves D80 empty-workspace token), `r` sets `no
     target or task selected`; no execution.
  2. `Node(NodeKey)` -- focusable; expandable iff it has non-empty `Needs` or `Used by`.
     Target actions `b/t/p/r/c` (build/test/pack/run/clean target); Task action `r`
     (run task); `b/t/p/c` on a Task row set status `task supports run only (r)` and do
     not spawn anything. `Enter`/`Space`/`Right` expands a node with children; `Left`
     collapses it.
  3. `ReferenceGroup { node, kind: Needs|UsedBy }` -- display-only group header, not
     keyboard-selectable; mouse click is consumed as no-op. Only non-empty groups are
     emitted when a node is expanded (no `Needs (0)`/`Used by (0)` rows; a leaf node
     has no expander and no children).
  4. `Reference { from: NodeKey, group, raw: String, resolved: Option<NodeKey> }` --
     focusable link row. `Enter`/left-click jumps: if resolved node exists in model,
     clear filter if needed, expand its section, select its `Node` row (keeping scroll
     visible); if resolved is `None` (artifact with no producer, nonexistent node,
     task/target missing), set status `reference <sanitized raw> is not a workspace
     node` (inert, no selection change). Target/task actions on reference rows set
     status `reference row not executable (Enter jumps)`; `Left`/`Right` no-op.
- Initial selection/focus (no filter): Targets focus; select first target node row if
  any target exists, else first task node row if any task exists, else the Targets
  section header. Empty workspace keeps selection on Targets section header (so existing
  `jb` -> `no target selected` behavior remains). After refresh/filter-clear use the
  restore rule in §1.
- Expansion state: `HashMap<NodeKey, bool>` (node expanded) and
  `targets_section_expanded`/`tasks_section_expanded` (default true). Expand state
  persists across filter/refresh for surviving node keys; removed keys pruned on
  refresh. Clicking expander glyph toggles expansion and selects that node, switching
  focus to Targets outline (does not execute).
- Keyboard in Normal mode, outline focused:
  - `j/k/Up/Down`: next/previous focusable outline row (skips display-only groups);
  - `PgUp/PgDn`: page by visible outline viewport rows; `Home/End`: first/last focusable
    row;
  - `Right`/`Space`/`Enter`: expand node/section or jump reference (for leaf node no-op);
  - `Left`: collapse node/section;
  - `/` enters Filter input; `F5`/`Ctrl-R` refresh; `?` Help; `Ctrl-P`/`:` Palette;
    `Tab`/`BackTab` cycle focus; `q` quit (or cancel+quit if running); `x` cancel.
- Mouse on outline: left click inside node/reference/section row selects it and focuses
  Targets outline; click on expander glyph toggles expansion (and selects node); click
  on display-only group is consumed no-op; click on reference jumps (same as Enter);
  wheel over outline moves focusable-row selection by 1 row (does not change focus);
  scrollbar click/drag takes priority over row selection (see scrollbar contract).
- Details for section/reference/inert rows: section shows `no node selected`; reference
  shows `reference: <sanitized raw>` and `resolved: target:<id>|task:<id>|not a node`.
- Task execution: `r` on Task constructs `TuiExecRequest { verb: "run", selector:
  "task:<id>" }`, worker uses same `run_with_mode(External)`/channel/cancel flow;
  task Running/Ok/Failed state keyed by `NodeKey` (survives filter hiding row); target
  `r` keeps previous target run verb behavior. CLI/line `--plain` task execution stays
  unchanged.

### 3. Terminal Session, Mouse Capture, Fallback, and Suspend

- `TerminalOps` gains `enable_mouse(&mut self) -> io::Result<()>` and
  `disable_mouse(&mut self) -> io::Result<()>`; `TerminalSession::enter_with(ops,
  mouse_requested)` returns with fields raw/alt/cursor_hidden/mouse/mouse_failed/
  restored. Entry order: raw, alternate screen, hide cursor, then if
  `mouse_requested` enable_mouse. If enable_mouse fails (including partial write),
  best-effort `disable_mouse()` (ignore its error), set `mouse_failed = true`,
  `mouse = false`, and continue `Ok(session)` (startup never fails because of mouse).
  If raw/alt/cursor fail, existing partial rollback applies.
- Exact capture bytes written by `RealOps` (also `PANIC_MOUSE` atomic set true only
  after `enable_mouse` succeeds and cleared on `disable_mouse`):
  - enable (in order): `\x1b[?1000h`, `\x1b[?1002h`, `\x1b[?1015h`, `\x1b[?1006h`
    (normal tracking + button-drag tracking + urxvt/SGR; no `?1003h` any-motion/hover);
  - disable (in order): `\x1b[?1006l`, `\x1b[?1015l`, `\x1b[?1002l`, `\x1b[?1000l`.
- Harmonized restore order (all normal/cancel/signal/draw-error/suspend paths and panic):
  1. if mouse armed: disable_mouse (best effort; error does not skip later steps);
  2. disable raw (normal/suspend; panic restores saved termios via tcsetattr);
  3. show cursor (`\x1b[?25h`);
  4. leave alternate screen (`\x1b[?1049l`);
  5. disarm panic flags.
  Byte-visible order is therefore always
  `?1006l < ?1015l < ?1002l < ?1000l < ?25h < ?1049l`; FakeOps call order is
  `mouse_off` (only if armed), `raw_off`, `cursor_off`, `alt_off`, `disarm`. Normal
  restore changes from D80's alt-before-cursor to match panic; existing restore tests
  and FakeOps expectations are updated.
- `emergency_restore()` (panic hook, UI thread only): if `PANIC_MOUSE` is true write
  mouse-disable bytes `\x1b[?1006l\x1b[?1015l\x1b[?1002l\x1b[?1000l`, then always
  write `\x1b[?25h\x1b[?1049l`, then restore saved termios if raw; ignores write
  errors and still restores termios/flags. With `--no-mouse`, `PANIC_MOUSE` is false so
  panic emits no mouse bytes. PTY restore tests assert exact ordered tokens on normal,
  panic, draw-error, external-signal and suspend paths and assert `--no-mouse` panic
  raw snapshot contains none of `?1000h/?1002h/?1006h/?1006l/?1015l/?1002l/?1000l`.
  `--no-mouse` (`mouse_requested=false`) emits NO enable/disable bytes in any path;
  FakeOps records zero `mouse_on`/`mouse_off` calls.
- Capture failure failpoint: debug-only `POLYORCH_TUI_TEST_MOUSE_FAIL=1` makes
  `RealOps::enable_mouse` write the first `?1000h` sequence then return `Err` without
  setting `PANIC_MOUSE` (simulates partial capture), driving cleanup; release builds
  ignore. Session calls disable_mouse best-effort, sets mouse=false/mouse_failed=true,
  UI starts keyboard-only. PTY assertions: raw contains `?1000h` then all four ordered
  disable tokens (`?1006l`, `?1015l`, `?1002l`, `?1000l`), screen shows
  `mouse:unavailable (keys)` (right-pinned footer) and status `mouse unavailable;
  keyboard only`, keyboard works, q exits 0, termios restored, no orphan child.
- Controlled suspend/resume (Ctrl-Z / SIGTSTP): raw Ctrl-Z is consumed in any input
  mode (not typed into filter/palette) and external SIGTSTP is caught by `SignalGuard`
  (handler only sets atomic `SUSPEND_REQUESTED`; no terminal I/O in handler).
  **Suspend is refused while an execution is running**: raw Ctrl-Z/SIGTSTP and external
  SIGTSTP set status `cannot suspend while execution is running; cancel first`, draw a
  frame, and do not stop the child/terminal. When idle, event loop: cancel scrollbar
  drag, restore TerminalSession with harmonized order, disarm panic flags, then call
  `raise(SIGSTOP)` (SIGSTOP cannot be ignored/blocked and stops even in orphaned PTY
  process groups; we do not restore/re-install SIGTSTP disposition). Signal handlers
  remain installed across the stop; after SIGSTOP returns (SIGCONT delivered), check
  `TERMINATE_REQUESTED` first: if set, do not re-enter UI; keep terminal restored and
  exit 1 (pending cancel/termination not lost). Otherwise re-enter TerminalSession with
  same `--no-mouse` request; recompute mouse mode (`on`/`off`/`unavailable` with
  warning if capture fails), keep SignalGuard untouched (no flag reset), mark dirty and
  redraw preserving model/log/filter/modal/outline/selection state. If re-enter fails,
  print sanitized error and exit 1. Tests: PTY `Ctrl-Z` and external SIGTSTP stop child
  (waitpid WUNTRACED — SIGSTOP works under setsid orphaned group), assert mouse-off/
  termios restored while stopped, SIGCONT redraws and keyboard/mouse state works, q
  exits 0; PTY `SIGTERM while stopped then SIGCONT` exits 1 with terminal restored and
  no hanging; PTY running Ctrl-Z refused with status and no stop; unit FakeOps order
  test; SIGSTOP itself is uncatchable (documented).
- Input mode state machine (single active mode, modal priority Palette > Help > Filter >
  Normal; modals never stack):
  - `Normal`: all pane keys below. `Ctrl-C`: if child running -> request cancel(false)
    and consume; else exit 0 (idle contract). `q`: if running -> request cancel(true)
    and consume; else exit 0. `Ctrl-Z`: controlled suspend from any mode.
  - `Filter`: printable chars (including `q j k r b t p c / ? :` and UTF-8) append to
    filter query (updates visible rows/selection/counts live); Backspace deletes last
    UTF-8 char; Ctrl-U clears; Up/Down move visible selection while keeping input focus;
    Enter applies query and returns Normal with filter still applied; Esc clears filter
    and returns Normal; Ctrl-C: if child running -> request cancel(false); else clear
    filter/close Filter and return Normal (does NOT exit); Ctrl-Z follows suspend policy;
    all other keys ignored. No `j/k` navigation while typing filter.
  - `Help`: `?`/`Esc` closes and resets help_scroll=0; `j/k/Up/Down` scroll 1 row;
    `PgUp/PgDn` page; `Home/End` top/bottom; mouse wheel scrolls; click outside closes
    (consumed); `q`, `b/t/p/r/c`, `x`, `F5`, `Ctrl-R`, `/`, `Ctrl-P`, `:`, `w`, `f`,
    Tab/BackTab/Left/Right/Enter/Space/Ctrl-U are consumed/ignored; `Ctrl-C`: if child
    running -> request cancel(false); else close Help and return Normal (does NOT exit);
    `Ctrl-Z` suspends/refuses per policy. Resize reflows Help lines and clamps scroll to
    max_top; title shows `Help  <scroll>/<total>` when scrollable.
  - `Palette`: search field always focused; printable chars (including `q j k r b t p
    c : ? /`) filter actions; Backspace deletes; Ctrl-U clears; Up/Down move selection
    in filtered action list (all filtered rows including disabled are selectable); Enter
    activates selected action; Esc closes; Ctrl-P closes; click outside closes consumed;
    wheel scrolls action list keeping selection visible; Ctrl-C: if child running ->
    request cancel(false); else close Palette and return Normal (does NOT exit); Ctrl-Z
    follows suspend policy; other controls ignored. No `j/k` action navigation (they are
    query chars). Matching: case-insensitive substring over title, action id, and
    shortcut text, without changing registry order; after query change selection clamps
    to first filtered row (enabled or disabled; if none no selection); no matches shows
    `No matching actions` and Enter/click no-op. Enter on disabled action sets status
    with its disabled reason and keeps palette open.
- Modal click outside: consumed (never falls through to pane row selection/focus);
  clicking inside modal only acts on modal rows/controls; mouse wheel over modal scrolls
  modal, not underlying pane. Unexpected/out-of-range mouse coordinates or right/middle
  button/double click/move/up without drag are ignored or only end active drag.

### 4. Layout, Focus, Status, Hints, and Styling

- Numeric vertical layout for area `(w,h)`:
  - `header_rows = 3 if h >= 12 else 2 if h >= 8 else 1` (clamped to h);
  - `remaining = h - header_rows`; `footer_rows = 2 if remaining >= 4 else 1 if
    remaining >= 1 else 0`; `body_h = remaining - footer_rows`;
  - footer rows: if 2 -> status row + hints row; if 1 -> hints row only with modal
    prompt/focus/mouse label (stored status suppressed while footer_rows<2, resumes when
    height allows); if 0 (h<=1 or no remaining rows) -> none; at `h=1` header row only,
    at `h=0` nothing. Header: 3 rows = title, counts, execution status; 2 rows = title,
    counts; 1 row = title only.
- Body layout thresholds (exact):
  - `w >= 96 && body_h >= 6` -> `Columns(24%, 33%, 43%)` (Targets/Details/Events);
  - else `w >= 64 && body_h >= 5` -> `Columns(28%, 30%, 42%)` (compact);
  - else `w < 64 && body_h >= 9` -> `Rows(30%, 30%, 40%)` (Targets/Details/Events);
  - else -> `Single` focused pane occupies full body; other pane rects are zero; title
    includes `[i/3]` where i is Targets/Details/Logs index.
  - `w==0 || h==0` -> no layout/draw; `1x1` safe (header only, no panics).
- Focus order `Targets -> Details -> Logs -> Targets` via `Tab`/`BackTab`; mouse click
  inner/outer pane sets focus; layout change keeps focus if visible or falls back to
  Targets (or nearest visible); Keys act on focused pane: `j/k/Up/Down` select outline
  (Targets), scroll wrapped details (Details), scroll log visual rows (Logs);
  `PgUp/PgDn/Home/End` page/first-last in Targets, page/top/bottom in Details,
  page/top(pause)/bottom(follow) in Logs. In Single mode footer hints show current
  focus `[1/3] Targets: ...`; Tab switches rendered pane.
- Persistent footer: status row (when footer_rows==2) shows modal prompt when
  Filter/Palette/Help active (e.g. `filter: lib_ (Enter apply, Esc clear)`, palette
  query/confirm, help hint), otherwise stored status if non-empty, otherwise `ready
  focus: <Focus>`. Hints row (whenever footer_rows>=1) is context-aware for Normal
  focus/mode, Filter, Help, Palette, Single; when footer_rows==1 the hints row carries
  modal prompt prefix/focus/mouse label and stored status is not drawn. Mouse mode label
  is rendered ONLY in the hints row, right-aligned via `footer_hints(width, tokens,
  mouse_label)`:
  - label mode: full label (`mouse:on` / `mouse:off (--no-mouse)` /
    `mouse:unavailable (keys)`) when `width >= 64`; compact label
    (`m:on`/`m:off`/`m:unavail`) when `width >= 16` and `<64`; omitted when `width <16`;
  - reserve `label.len()` columns (plus 2 gap if left tokens exist); left area tokens
    are built in priority order for current mode: required tokens first (`Tab focus`,
    `? help`, `q quit`; modal modes use context tokens), then optional context tokens
    (`b/t/p/r/c run`, `r task`, `/ filter`, `F5 refresh`, `x cancel`, `f follow`, `w
    wrap`, `j/k scroll`); include each next token only if it fits with `  ` separator in
    remaining left width; never split/overflow token; label right-aligned at
    `width - label.len()`;
  - at 100x30 full label plus required/optional Normal-target tokens fit; at 60x18
    compact label plus required tokens fit; at 40x10 compact label plus shortened
    required tokens (`Tab`, `? help`, `q quit`) fit; width<16 omits label and renders
    fitting tokens only; width0/tiny no draw. Header has no mouse label. Status lifetime:
    latest status wins; modal prompt overlays without
  erasing stored status and stored status resumes after modal closes/height allows;
  selection/mouse actions do not clear status; `Esc` in Normal closes Help/Palette/
  clears Filter; in Normal clears applied filter first if non-empty, else clears stored
  status; refresh/task errors/successes set status; startup capture failure sets
  `mouse unavailable; keyboard only`. Status row kind colors: Success green, Error
  red, Info default; no-color keeps token text and uses BOLD for Error/Success.
- Execution feedback: running status updates `running <verb> <selector> (<elapsed>s)`
  at most 4 Hz while not cancelling; `x`/Ctrl-C sets `cancelling <verb> <selector>`
  immediately (or `... (will quit after cleanup)` for q) and draws before next event;
  force deadline sets `force killing ...` and draws one final frame before restoring +
  exit 1; `q` waiting for Done draws the waiting status; Done sets
  `<verb> <selector> exited <code>` (Success if 0, Error otherwise), and cancelled
  appends/overrides with `<verb> <selector> cancelled` status while status line keeps
  exited log line. Task verbs use same flow; target/task states update by NodeKey even
  if row filtered out. Empty states: outline empty `Targets (0)` / `Tasks (0)` with
  inert hint `no targets`/`no tasks` (and filter no-match row); Events empty
  `no events yet - press ? for keys` plus second line `b builds target; r runs selected
  target/task` (fits when width permits; tests check first line). Details no
  target/filter row shows `no node selected`/reference info.
- Colors/styles (respect `color_enabled(flag_no_color, no_color_env)`):
  - color disabled when `--no-color` OR `NO_COLOR` env is present via `var_os` and
    non-empty (`OsString::is_empty` false; non-UTF8 non-empty disables); empty
    `NO_COLOR=""` does not disable; OR semantics; `--no-color` remains accepted globally
    (line/CLI output unchanged/no-op) and disables TUI colors; `--no-mouse` is TUI-only;
    neither flag forwarded to child; `usage()` lists `--no-mouse --no-color`. Pure helper
    `color_enabled(flag_no_color: bool, no_color_val: Option<&std::ffi::OsStr>) -> bool`
    tested with None/Some("")/Some("1")/non-UTF8 OsStr; run reads `var_os` once.
  - color mode: focused pane border cyan/bold + title prefix `▸`; non-focused normal
    border; selected row reversed+bold; Running yellow, Ok green, Failed red; event
    Error/Diagnostic/Failed red, Stderr yellow, Success green, Log/default default;
    status kind color as above; modal popup border cyan/bold.
  - no-color mode: no fg colors; focused pane title `▸`/border bold, selected row
    reversed+bold, state suffixes `[running]/[ok]/[failed]` and event semantic prefixes
    (`error`, `stderr:`, `diagnostic`, `run success`, `exited <n>`) remain; error/
    success status or event lines BOLD; tests assert no fg colors set and tokens remain.
  - Help content includes `Keybindings`, mouse click/wheel/drag, `--no-mouse` fallback,
    copy/paste tradeoff (`mouse capture intercepts terminal selection; use --no-mouse
    or terminal bypass modifier such as Shift/Option`), `--no-color`/`NO_COLOR`, Workspace
    Outline/Tasks/Needs/Used by/reference jump, palette/filter/refresh/follow/wrap/
    cancel/quit/help, line-mode note.

### 5. Logs and Details Scrolling

- `LogEntry { id: u64 (monotonic), text: String, kind: LogKind }`; `LogKind` classified
  at push from rendered line: Error (`error `, `diagnostic `, contains ` failed ` or
  `failed exit=`), Stderr (`stderr:`), Success (`run success`, ` success `, ` exited 0`),
  Log (`log `), Default. `LogKind` drives color/bold style, not text rewriting; text
  remains D80-sanitized and bounded (5000 lines/8 MiB total by bytes).
- Display-width wrapping: `wrap_line_display(text, width, wrap)` uses terminal display
  width (Unicode width via direct `unicode-width` dependency if needed + license
  manifest update; width max 1). Edge rules pinned: zero-width/combining/format chars
  attach to the previous chunk char; leading zero-width with no previous chunk attaches
  to the start of the current chunk; a wide (width 2) char with only 1 column remaining
  moves to a new chunk (if width<2 place it in its own clipped chunk); `\t` counts as
  width 1 and is rendered as a single space in TUI display rows (sanitizer API still
  preserves tabs); other sanitized control escapes are ordinary ASCII; empty line = one
  empty row. Tests compare row widths against TestBackend cells for ASCII/CJK/emoji/
  combining/leading-zero-width/tab. Wrap default ON; `w` toggles wrap and status `log
  wrap on/off`; `wrap=false` keeps 1 visual row per entry (clipped by renderer).
- Bounded wrap layout cache: `LogLayout { generation, width, wrap, line_rows:
  VecDeque<usize>, total_rows: usize }` stores only one row count per original log line
  (max 5000 entries; never per-visual-row Strings, so width=1 never materializes
  millions of rows). Push appends one `line_rows` count and updates `total_rows`;
  front eviction pops one `line_rows` count (VecDeque O(1)) and subtracts; width/wrap
  change recomputes counts in one pass over retained <=5000 lines/text bytes with a
  `wrap_counter` for tests. Rendering builds only the visible viewport slices (<=height
  rows) as `Vec<LogRow { line_id, row_in_line, text }>` by scanning `line_rows`
  forward/backward to the target offset (at most 5000 count reads; no full text wrap
  per draw); repeated draws at same generation/width/wrap do zero rewraps. Tests assert
  rewrap counter zero per draw, append/evict incremental counts, width=1 worst case
  memory bounded to O(lines), and 5000-line/8 MiB responsive draw budget.
- Drift-free paused follow: when `follow=true`, view shows bottom rows; upward wheel/
  PgUp/Home sets `follow=false` and `anchor = first visible row identity
  { line_id, row_in_line }`; new appends/evictions keep the same anchor (if anchor line
  evicted -> clamp to oldest retained row 0; if wrap/width change -> clamp row_in_line
  in new wrapped line; if content shorter than viewport -> clamp); downward wheel/PgDn
  or `End` returns to bottom and resumes `follow=true`; `f` toggles follow (pausing
  anchors current bottom top, resuming goes bottom); indicators in Events title:
  `Events (N lines) [follow|paused] [wrap|nowrap]` (keeps `Events (N lines)` token).
  `Home` pauses at top row 0; `End` resumes follow. `Logs` wheel 3 visual rows/notch;
  outline wheel 1 row; details wheel 3 visual rows.
- Details: wrap with same display-width helper; viewport shows slice from
  `detail_scroll`; focus Details `j/k` 1 row, PgUp/PgDn by viewport, Home top, End max;
  wheel 3 rows; scrollbar drag/track; clamp into `[0, max_top]`; selection change resets
  `detail_scroll=0`; width/resize recompute wrap and clamp. Long needs/dependents reachable.
- Dirty redraw: event loop redraws when input/mouse/resize/modal/log change or running
  status timer tick (max 4 Hz elapsed updates), not on idle 50 ms poll timeouts; busy
  output remains responsive to input (existing continuous-output PTY test maintained).

### 6. Scrollbars, Hit Testing, and Mouse Behavior

- Each scrollable pane (outline, details, events) draws a 1-column vertical scrollbar
  on the rightmost inner column iff `total_rows > viewport_rows` (and viewport height>0,
  inner width>=2); content wrap width uses inner width minus 1 when scrollbar visible
  (compute with candidate width and confirm overflow; stable one-pass test). Hidden when
  content fits. `--no-mouse` still displays scrollbar position indicator but ignores
  thumb/track mouse events.
- Geometry (integer arithmetic; `round_half_up(num, den) = (num + den/2) / den` for
  den>0; multiplications use u64/u128 saturating):
  `track_h = viewport_rows`, `thumb_h = max(1, min(track_h, (track_h *
  viewport_rows) / total_rows))` (integer division, min 1), `max_offset = total_rows -
  viewport_rows`, `thumb_top = if max_offset==0 || track_h==thumb_h {0} else {
  round_half_up(offset * (track_h - thumb_h), max_offset) }`; track rect = rightmost
  inner column rows `0..track_h` (outside border); thumb rect = rows
  `thumb_top..thumb_top+thumb_h`. Inverse drag: `denom = track_h - thumb_h`; `offset =
  if denom==0 || max_offset==0 {0} else { round_half_up(top * max_offset, denom) }`.
  Because thumb positions are quantized (`denom+1` choices), assert `thumb_top ->
  offset -> thumb_top` drift <=1 row (stable direction), NOT `offset -> thumb_top ->
  offset` <=1 (bounded by `ceil(max_offset/(denom+1))`); tests cover both and document
  the quantization bound.
- Hit priority: pane scrollbar column hit is tested before row clicks; clicking thumb
  starts `ScrollDrag { pane, grab_offset = click_y - thumb_top }` and consumes (no row
  selection/focus change); Drag events update `thumb_top = (mouse_y - grab_offset)
  .clamp(0, track_h-thumb_h)`, convert to `offset = if denom==0 {0} else { round(top *
  max_offset / denom) }` and apply to pane; Up(any button) or mouse outside layout ends
  drag; any geometry/content-changing operation cancels active drag before changing
  state: resize, expand/collapse/section toggle, filter change, help/palette/filter
  modal open/close, refresh, wrap toggle, follow toggle, suspend, signal/exit. Track click
  (outside thumb) centers thumb at click (`desired_top = (click_y - thumb_h/2).clamp(0,
  track_h-thumb_h)`) and sets offset proportionally; zero denominator -> offset 0.
  Because row click is skipped when scrollbar is hit, no selection leakage. For Events
  pane scrollbar drag/track click: setting offset below `max_offset` sets `follow=false`
  and anchors the first visible visual row (same anchor rule as wheel/PageUp); reaching
  `max_offset`/bottom sets `follow=true`; append/evict keeps anchor drift-free. Unit
  tests cover clipping, thumb=1, single-row track, max_offset=0, rounding tie cases,
  drag past ends, track click, drag invalidation on wrap/follow/refresh/expand/collapse,
  logs follow/anchor update, and row non-selection.
- Mouse event hit testing uses `LayoutAreas` stored from last draw, with outer pane
  rects for focus/click-outside and inner content rects for row mapping (border/title
  rows/cols excluded). Outline row index = `outline_scroll + (inner_y_click - inner.y)`;
  map through current flattened visible rows; include expander glyph hit region at row
  start (`▸`/`▾`/`▶`/`▼` 1–2 display columns + spacing, deterministic helper) before
  row select. Details/Events clicks focus pane; wheel over pane scrolls hovered pane
  without changing focus; modal overlays intercept all clicks/wheel within; outside
  click closes modal consumed (no fallthrough). Palette row mapping uses filtered,
  scrolled action list and inner content rows.

### 7. Action Palette

- Open `Ctrl-P` or `:` from Normal; closes filter if any; Palette input active; registry
  `Action { id, title, shortcut: Option<&str>, enabled(ctx) -> Result<(), &'static str>,
  run }`. Initial actions and availability:
  - `target.build/test/pack/run/clean`: enabled only when selected row is Node(Target)
    and no job running; disabled reasons `no target selected`, `reference/section row
    selected`, `task selected (use task.run)`, `execution already running`.
  - `task.run`: enabled only selected Node(Task) and no job running; disabled reasons
    analogous (`select a task`, `execution already running`).
  - `execution.cancel`: enabled while child running; otherwise `no running execution`.
  - `view.refresh`: enabled when idle; otherwise `execution already running`.
  - `view.filter`: opens Filter input (closes palette).
  - `logs.toggle_follow`, `logs.toggle_wrap`: view actions, always enabled.
  - `outline.expand_selected`, `outline.collapse_selected`: enabled when selected node
    has expandable state; disabled reason otherwise. `outline.expand_all`,
    `outline.collapse_all`: enabled when target/task nodes exist.
  - `help.show`: opens Help (closes palette).
  - **No `quit` action in palette** (quit only `q` in Normal/modal policy).
  - `target.clean` is destructive: Enter/click on it enters palette confirm state
    showing exact selected target (`Clean target:<id>? Enter again to confirm, Esc
    cancel`); second Enter/click executes; any query edit/Esc cancels confirm. All other
    executing actions (`build/test/pack/run` target/task, cancel) act immediately like
    their shortcut keys; view actions immediate. No shell/command text inputs/params.
- Palette popup geometry: uses shared `popup_geometry(area)`; when `None` no popup is
  drawn/hit-tested. When `Some`: inner row 0 = query line (`> query_`) or confirm prompt
  (`Clean target:<id>? Enter again to confirm, Esc cancel`); inner rows 1..inner_h =
  action viewport (`palette_viewport_rows = inner_h.saturating_sub(1)`, may be 0 when
  inner_h==1: only prompt row drawn, row Enter/click no-op/status `terminal too small
  for action palette`); scroll offset keeps selected visible among viewport rows; title
  `Actions (<filtered>/<total>)` or `Actions (confirm)`; rows show title, shortcut hint
  (e.g. `b`, `r`, `F5`), disabled reason `(disabled: <reason>)`; no-results row
  `No matching actions`; filtering matches title/id/shortcut substring
  case-insensitively in registry order; mouse hit-test maps inner content rows with
  `inner_y > inner.y` to `palette_scroll + (inner_y - inner.y - 1)` (guarded by
  `palette_viewport_rows>0`); clicking a row: enabled non-clean action executes
  immediately, disabled row only selects + sets disabled status, clean row enters
  confirm; click outside closes consumed; wheel scrolls; `--no-mouse` keyboard fully
  works.
- Palette action dispatch always closes the Palette before running/dispatching the
  action (including `view.refresh`, build/run/cancel, expand/collapse, follow/wrap);
  `view.filter`/`help.show` close Palette then open Filter/Help. `target.clean` confirm
  is bound to `(action_id="target.clean", NodeKey captured)`; any query change,
  Up/Down/wheel selection change, click on a different row, palette close/reopen,
  refresh, or resize cancels confirmation; clicking the same clean row while confirming
  or second Enter re-validates same action+selected NodeKey is still enabled before
  executing; clicking a different row cancels confirm and selects that row without
  executing. Normal-mode `c` shortcut remains direct
  existing D80 behavior (explicit key; help documents it); palette clean is the guarded
  path because type-to-filter+Enter is accidental-prone.
- Action tests assert every initial action present, enabled/disabled reason per context
  (Target/Task/Section/Reference/running/idle), no-quit, clean confirm, no-results,
  filtered+scrolled click mapping, and absence of arbitrary shell/parameter action.

### 8. Help, Hints, Docs, and Contract Markers

- Shared popup geometry for Help and Action Palette: `popup_geometry(area) -> Option<
  PopupGeom { outer, inner }>`: compute `outer_w = area.width.saturating_sub(4).clamp(1,78)
  .min(area.width)`, `outer_h = area.height.saturating_sub(2).clamp(1,20).min(area.height)`;
  if `outer_w < 3 || outer_h < 3` return `None` (no popup drawn/hit-tested; modal stays
  active via footer prompt/hints, Esc closes, mouse clicks ignored, palette Enter sets
  status `terminal too small for action palette` and does not execute). Otherwise center
  `outer` (`x = area.x + (area.width-outer_w)/2`, same y), `inner_w =
  outer_w.saturating_sub(2)`, `inner_h = outer_h.saturating_sub(2)` (both >=1 when
  Some), `inner = Rect(outer.x+1, outer.y+1, inner_w, inner_h)`. All subtraction is
  saturating; tests assert `1x1/0x0/6x5` modal open/resize no panic and no hit rects.
  Help and Palette both store their `Option<PopupGeom>` from last draw; mouse click
  inside/outside uses stored rects only when `Some`.
- Help overlay (`?`): uses `popup_geometry`; scrollable (save `help_scroll`, reset on
  close/open; clamp `max_top = wrapped_rows.len().saturating_sub(inner_h)` on resize/
  reflow; title `Help  <top+1>/<total>` when scrollable else `Help`), content wrapped
  with `inner_w` and shows `inner_h` rows; wheel scrolls; content covers all keys/
  mouse/fallback/
  copy-paste/NO_COLOR/outline/tasks/references/palette/filter/refresh/follow/wrap/
  cancel/quit/line-mode/thin-frontend, compact reflow. Existing token `Keybindings`
  remains in title or first line.
- Footer hint token lists (builder fits whole tokens by priority; required Normal tokens
  are `Tab focus`/`Tab` compact, `? help`, `q quit`; tests check 100x30 and 60x18/40x10
  compaction):
  - Normal Targets: required `[Tab focus, ? help, q quit]`; optional `[j/k select,
    b/t/p/r/c run, r task, / filter, F5 refresh, x cancel]`;
  - Normal Details: required `[Tab focus, ? help, q quit]`; optional `[j/k/PgUp/PgDn
    scroll, / filter, F5 refresh]`;
  - Normal Logs: required `[Tab focus, ? help, q quit]`; optional `[j/k scroll,
    f follow, w wrap, End follow, x cancel]`;
  - Filter: prompt in status row when footer_rows==2 (`filter: <query>_ (Enter apply,
    Esc clear)`), hints tokens `[Enter apply, Esc clear, Tab ignored]`; footer_rows==1
    shows clipped `filter: <query>_` as left text + right label;
  - Help: tokens `[j/k scroll help, ?/Esc close]`; Palette: `[type filter, Up/Down
    select, Enter run, Esc close]`;
  - Single mode: required token `<Focus> [i/3]  Tab next pane  ? help  q quit` (fit
    if width allows, otherwise prioritized shorter tokens);
  - Status/modal prompt row clipped to width; tiny footer_rows==0 draws none;
    footer_rows==1 uses hints row only.
- Wrapper `polyorch.sh tui_usage`: full-screen default, `--plain`, `--no-mouse` (mouse
  capture tradeoff/copy-paste), `--no-color`/`NO_COLOR`, Workspace Outline/Targets+
  Tasks/references, scrollbar drag/wheel, Action Palette, keys/cancel/restore/exit
  notes. `scripts/check-entry.sh` asserts captured `tui -h` contains `full-screen`,
  `--plain`, `--no-mouse`, `--no-color`, and keeps static/no-binary checks; add
  self-test/selftest case or planted negative proof that missing a required help term
  is caught.
- Docs files to update explicitly: `docs/derived/cli.md` (TUI contract now full-screen
  Workspace Outline Target+Task + mouse/scrollbar/palette/filter/suspend/fallback/
  copy-paste/no-color; preserve `Client ordering` paragraph order MCP->TUI->IDE and all
  existing markers), `docs/tutorials.md` (section 11 new controls/examples/line-mode
  split; preserve existing markers), `polyorch.sh`, `scripts/check-entry.sh`,
  `docs/derived/outline.md`, `docs/architecture.md` (client/phase sections no longer
  say targets-only/first line-only), `docs/modules/05-surface-inventory.md`,
  `docs/README.md`, `docs/plans/README.md` (D81 completed + evidence link),
  `README.md`, `README_zh.md`, `CONTRIBUTING.md` as needed,
  `examples/README.md`, `examples/tutorial/README.md`,
  `docs/plans/next-gen-orchestrator/PLAN.md` T2B-9/D80/D81 wording and
  `docs/plans/next-gen-orchestrator/DESIGN.md`/`ARCHITECTURE.md` stale targets-only
  statements (ARCHITECTURE.md ~line 477 explicitly updated), `docs/plans/README.md`
  binding adjudications note D78/D79/D80/D81, `docs/derived/cli.md:38` and
  `docs/modules/05-surface-inventory.md:15` global flags add `--no-mouse` and clarify
  `--no-color` TUI/line semantics,
  `crates/polyorch-cli/tests/tui_view.rs` (new markers: ratatui, alternate screen,
  Keybindings, --plain, ./polyorch.sh tui, --no-mouse, --no-color, NO_COLOR,
  Workspace Outline, Targets (, Tasks (, Needs, Used by, Action Palette, Ctrl-P,
  scrollbar, drag, mouse:on, mouse:off, mouse:unavailable, clipboard/copy-paste;
  preserve client ordering ordering test; new `docs_no_stale_targets_only_tui_wording`
  test reading `docs/derived/cli.md`, `docs/tutorials.md`, `docs/derived/outline.md`,
  `docs/architecture.md`, `docs/modules/05-surface-inventory.md`, `docs/README.md`,
  `docs/plans/next-gen-orchestrator/{PLAN,DESIGN,ARCHITECTURE}.md`, `README.md`,
  `README_zh.md`, `CONTRIBUTING.md`, `examples/README.md`, `examples/tutorial/README.md`
  and rejecting case-insensitive regexes `targets[- ]only`, `TUI thin client`,
  `line-oriented TUI`, `line-oriented target view`, `full-screen interactive
  CMake-style TUI is deferred`, `TUI thin prototype` (historical plans/whitepaper
  excluded). Task 6 must remove the current matches it catches, including
  `docs/derived/cli.md:105-106`, `docs/tutorials.md:413`,
  `docs/derived/outline.md:10,43,60,87` and
  `docs/plans/next-gen-orchestrator/PLAN.md:136`; the new text describes unified
  Workspace Outline Targets/Tasks and line-mode split truthfully),
  `crates/polyorch-cli/tests/t2c_ide.rs`
  (unchanged test, run and negative proof), `.agents/memorys/status.md`,
  `.agents/memorys/decisions.md` D81 landed addendum + decisions INDEX,
  `docs/governance/CONTEXT-BUDGET.md`, `docs/governance/d81-tui-evidence.md`,
  `AGENTS.md` hand-maintained prose only.
- Budgets at D81 start: `status.md` 7784/8000 B (216 B headroom), `AGENTS.md`
  16317/16384 B (67 B headroom), instructions 53493/65536 B. Task 6 must compress
  existing hand-maintained prose before adding D81 lines (target: status.md <=7900 B
  after edits, i.e. keep >=100 B headroom; AGENTS.md <=16350 B after edits, i.e. keep
  >=34 B headroom) by shortening existing hand-maintained paragraphs in Phase/Open
  Items/Verification and AGENTS OVERVIEW/NOTES, never generated regions; run
  `context-budget-check.py --write`, `decisions_archive.py --write-index`,
  `agents-cli.py sync`, then checks.

## Automated Test & Acceptance Matrix

All commands run from repo root with pinned toolchain. Every row maps to named tests
or checks; no requirement is accepted on prose review alone.

| ID | Acceptance | Named automated evidence | Task |
|---|---|---|---|
| B1 | Session/mouse lifecycle: enable only when requested; exact enable/disable sequences and order on all paths; partial cleanup on capture failure; panic/signal/draw-error restore; `--no-mouse` emits no capture incl panic; `--no-color`/NO_COLOR precedence/no child forwarding; controlled SIGSTOP suspend/resume, refuse while running, preserve pending SIGTERM | Unit: `terminal_session_restore_is_idempotent`, `terminal_session_partial_init_rolls_back`, `terminal_session_mouse_failure_degrades_and_cleans_up`, `terminal_session_no_mouse_never_enables_capture`, `terminal_session_restore_failure_continues_cleanup`, `color_enabled_precedence`, `child_args_never_forward_plain_mouse_or_color`; PTY: `tty_fullscreen_no_mouse_fallback`, `tty_fullscreen_no_mouse_panic_has_no_mouse_bytes`, `tty_fullscreen_mouse_capture_failure_falls_back`, `tty_fullscreen_restore_disables_all_mouse_modes` (normal/panic/draw-error/external signals all assert `?1006l`<`?1015l`<`?1002l`<`?1000l`<`?25h`<`?1049l`), `tty_fullscreen_suspend_resume_ctrl_z_and_sigtstp`, `tty_fullscreen_suspend_resume_sigterm_while_stopped`, `tty_fullscreen_suspend_running_refused`, `suspend_reenter_failure_reports_error_and_exits_one` (unit with FakeOps/entry seam) | 1 |
| B2 | Modal/key state machine: Filter/Help/Palette precedence; typing q/j/k/r does not trigger globals; Ctrl-C running/idle/modal; Ctrl-Z policy; help scroll/reset/reflow/click-outside consumed; filter Esc clear/counts/live selection; filter-mode mouse; status lifetime and hints persistence/right-pinned mouse label | Unit: `modal_key_precedence_matrix`, `filter_typing_includes_global_letters_and_updates_counts`, `filter_mouse_click_selects_and_wheel_scrolls_only`, `help_scrolls_resets_clamps_on_resize`, `footer_status_and_hints_persist_together`, `footer_mouse_label_pinned_and_hints_tokens_fit`, `click_outside_modal_is_consumed_without_fallthrough`, `status_lifetime_and_modal_prompt_priority`, `modal_prompts_sanitize_control_and_bidi_input`; PTY: `tty_fullscreen_help_scroll_and_key_precedence`, `tty_fullscreen_filter_input_and_modal_keys` | 3,4,5 |
| B3 | Workspace model/references/tasks: canonical `(kind,id)` identity incl same-id collision; direct graph edges normalized for `#verb`, task refs, artifact producer, dedupe/order; no forced parent; Needs/Used by groups hidden when empty; task `r` runs `run task:<id>`, target `b/t/p/r/c`, task `b/t/p/c` disabled no spawn; lazy describe cache/retry-until-refresh/error; Details `dependents` from direct reverse index; task details `-`; section/node/reference/group semantics; initial selection; filter preserves refs/counts and never matches lazy adapter; refresh atomic/preserves state/read-only/refuses running | Unit: `workspace_snapshot_handles_target_task_same_id`, `reference_normalization_handles_verb_artifact_diamond_and_dedupe`, `outline_flatten_expand_collapse_section_and_group_rules`, `outline_filter_preserves_references_and_counts`, `filter_matches_only_id_selector_kind_not_adapter`, `outline_reference_jump_and_inert_ref_status`, `lazy_describe_cache_and_error_event`, `graph_load_failure_keeps_tui_usable_and_logs_error`, `task_execution_request_and_disabled_target_verbs`, `refresh_preserves_selection_states_logs_filter_expansion`, `refresh_refuses_while_running` and `refresh_keeps_old_model_on_graph_error`, `node_state_updates_by_key_when_filtered`, `task_run_uses_external_engine_cancel_reap`; `detail_lines_render_all_fields_with_dashes_for_absent` (Details `dependents` from model direct reverse index, task absent `-`); PTY: `tty_fullscreen_workspace_outline_tasks` (targets+tasks+diamond+artifact fixture: initial selection, expand/collapse, needs/usedby, task `r` marker, `b` disabled/no marker, task details, selection identity), `tty_fullscreen_filter_refresh_tasks` (filter counts/refs/selection, F5 refresh preserves logs/filter/expansion/selection and creates no `.polyorch`/lock, refresh refused while fake uv sleeps) | 2 |
| B4 | Layout/focus/status/styles: exact numeric thresholds/header/footer collapse incl h=1/2; wide/compact/stacked/Single focus cycling; focus title prefix/styles; color vs no-color cells/tokens; state colors/suffixes; event styles; dirty redraw; tiny footer exceptions | Unit: `layout_responsive_boundaries` (96x10,95x10,64x12,63x18,63x12,40x10,1x1,0x0; header/footer/body sizes; Single panes), `focus_order_and_visible_fallback_all_modes`, `draw_renders_shell_and_help_without_panicking_at_small_sizes`, `focus_title_prefix_and_style_cells`, `draw_color_and_no_color_cells_and_tokens`, `empty_state_hints_for_targets_tasks_filter_and_events`, `dirty_draw_not_enabled_by_idle_poll`, `force_deadline_renders_notice_before_exit`; PTY: `tty_fullscreen_navigates_help_and_resizes` (100x30 wide -> 60x18 stacked -> 40x10 Single, focus titles/panes), `tty_fullscreen_focus_cycle_and_footer_hints` | 3 |
| B5 | Logs/details: display-width wrapping incl CJK/emoji/combining/wide-char boundary/leading zero-width/tabs; wrap toggle; bounded per-line cache zero rewrap per draw and O(lines) memory; drift-free paused anchor across append/evict/resize/wrap/scrollbar; follow/paused/wrap indicators; details wrap/scroll/reset/clamp; wheel/keys per focus | Unit: `wrap_line_display_width_cjk_emoji_combining_and_edge_cases`, `log_layout_cache_incremental_append_evict_and_zero_rewrap_per_draw`, `log_follow_paused_anchor_survives_append_eviction_and_resize`, `log_wrap_toggle_clamps_anchor_and_indicators`, `log_scrollbar_drag_sets_paused_anchor`, `details_scroll_wraps_clamps_and_resets_on_selection`, `large_log_5000_lines_responsive_below_budget`; PTY: `tty_fullscreen_log_follow_wrap_and_details_scroll`, `tty_fullscreen_continuous_output_stays_responsive` (updated) | 3,4 |
| B6 | Mouse interactions and scrollbars: click outline/reference/expander/pane with scroll offset/expansion; wheel hovered pane without focus change; scrollbar integer overlap/rounding/tie semantics thumb/track/drag/track-click; row non-leak priority; drag lifecycle cancel on resize/expand/collapse/filter/refresh/wrap/follow/modal/suspend/signal/exit/close; `--no-mouse` indicator visible but drag clicks ignored; palette/help geometry/outside consumed | Unit: `outline_hit_test_respects_scroll_offset_and_expansion_and_expander`, `scrollbar_geometry_thumb_track_drag_and_track_click`, `scrollbar_hit_priority_blocks_row_selection`, `scrollbar_drag_cancel_on_geometry_changes`, `wheel_scrolls_hovered_pane_without_focus_change`, `palette_hit_test_uses_filtered_scrolled_rows`, `palette_popup_geometry_hit_rects`, `out_of_range_and_non_left_mouse_ignored`; PTY: `tty_fullscreen_outline_mouse_select_expand_reference`, `tty_fullscreen_mouse_wheel_and_scrollbar_drag_track_click` (SGR codes down=0, drag=32, up=m, wheel=64/65; scrollbar column rows from 100x30 layout; asserts no row selection change on scrollbar), `tty_fullscreen_no_mouse_scrollbar_indicator_and_drag_ignored` | 4 |
| B7 | Action Palette: Ctrl-P/`:` open/close; search filters title/id/shortcut without global keys; Up/Down select incl disabled; Enter execute/disabled reason; no results; row title/shortcut/disabled reason; full initial action coverage/context enable/disable; clean two-step confirm bound to action+NodeKey, cancel on selection/query/close/resize; no quit action; all actions close palette before dispatch; mouse click/wheel/outside; `--no-mouse` keyboard | Unit: `action_registry_covers_initial_actions_and_disabled_reasons`, `palette_filter_select_execute_disabled_and_no_results`, `palette_clean_requires_confirmation_and_no_quit`, `palette_confirm_cancels_on_selection_change`, `palette_typing_does_not_trigger_global_keys`, `palette_refresh_closes_before_dispatch`, `palette_click_executes_only_filtered_scrolled_rows`, `palette_popup_geometry_hit_rects`; PTY: `tty_fullscreen_action_palette_keyboard_and_mouse` (opens via Ctrl-P and `:`, filters `q/j/r`, executes refresh/follow/wrap/help/task run with palette closed, clean confirm/cancel, disabled reason, no results, click outside consumed, `--no-mouse` variant) | 5 |
| B8 | Docs/wrapper/help/budget/evidence: exact markers in cli/tutorials and new ones, wrapper help content, Client ordering preserved, stale targets-only wording test, no stale global flag lists, status/AGENTS caps/trim targets, evidence with 55 single-defect negative proofs | `cargo test -p polyorch-cli --test tui_view --test t2b_tui --test t2c_ide` (`docs_no_stale_targets_only_tui_wording` included); `bash scripts/check-entry.sh --self-test && bash scripts/check-entry.sh`; `python3 scripts/check-docs-links.py --self-test && python3 scripts/check-docs-links.py`; `python3 scripts/ci/check-doc-examples.py --self-test && python3 scripts/ci/check-doc-examples.py`; `python3 scripts/check-conventions.py`; `python3 scripts/context-budget-check.py`; `docs/governance/d81-tui-evidence.md` | 6 |
| B9 | Full gates/lanes and existing regression suite: all D80 line/fullscreen PTY/signal/secret/safety/quickjs/etc tests remain green (with listed expectation updates), no new `#[ignore]`, fmt/clippy/workspace tests/check.sh six lanes | `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets --locked -- -D warnings`; `cargo test --workspace --locked`; `bash scripts/check.sh --strict`; six `scripts/ci/run-lane.sh` lanes; evidence file records counts | 6 |

### Existing tests/docs requiring explicit update (do not silently rewrite)

- Unit in `tui_fullscreen.rs` (exact names): `terminal_session_restore_is_idempotent`
  (new harmonized restore order), `terminal_session_partial_init_rolls_back` (mouse fail
  path), `describe_error_marks_unknown_adapter_and_sanitizes_event` (NodeKey/direct
  dependents), `detail_lines_render_all_fields_with_dashes_for_absent` (kind + model
  dependents), `navigation_focus_scroll_and_help_transitions` (3-pane Focus/modal keys),
  `empty_targets_navigation_and_execute_keys_are_safe` (Tasks section/empty selection),
  `log_buffer_visible_clamps_for_empty_short_and_long_logs` and
  `log_buffer_retains_bounded_lines_and_bytes` (replace line-based `visible` with
  wrapped/count/anchor/cache equivalents preserving cap assertions),
  `layout_helpers_are_safe_for_tiny_and_zero_areas` (new LayoutAreas/thresholds),
  `draw_renders_shell_and_help_without_panicking_at_small_sizes`,
  `draw_renders_empty_targets_and_events_state`,
  `drain_caps_per_tick_and_flushes_lines_before_done`,
  `service_running_exits_on_pending_quit_after_done` (NodeKey/status fields), plus new
  tests named in B1-B7.
- PTY in `tests/tui_exec.rs`: line-mode tests stay unchanged (`--plain`); enabled
  full-screen tokens `Targets (`, `Events (0 lines)`, `Details`, `Keybindings`,
  `selector: target:...` preserved where possible; update
  `tty_fullscreen_renders_workspace_and_restores`,
  `tty_fullscreen_empty_workspace_usable`,
  `tty_fullscreen_navigates_help_and_resizes`,
  `tty_fullscreen_panic_restores_terminal`,
  `tty_fullscreen_draw_error_restores_terminal`,
  `tty_fullscreen_external_signals_idle_exit_one_and_restore`,
  `tty_fullscreen_external_sigterm_active_reaps_group`,
  `tty_fullscreen_worker_panic_cleans_group_and_stays_usable`,
  `tty_fullscreen_ui_panic_after_child_start_restores_and_kills_group`,
  `tty_fullscreen_continuous_output_stays_responsive`,
  `tty_fullscreen_failure_target_stays_usable`, `tty_fullscreen_executes_targets_and_updates_state`
  (`beta [ok]` suffix preserved in both color and no-color modes: state suffixes are
  text tokens, color only adds styling), `tty_fullscreen_secret_canary_stays_redacted`,
  `tty_fullscreen_safety_sanitizes_control_and_non_utf8_output`,
  `tty_fullscreen_child_crash_fallback_remains_usable`,
  `tty_fullscreen_cancel_x_stays_usable`, `tty_fullscreen_cancel_ctrl_c_stays_usable`,
  `tty_fullscreen_q_during_run_cancels_and_reaps_exits_zero`,
  `tty_fullscreen_early_cancel_after_b_still_cancels`,
  `tty_fullscreen_cancel_ignores_sigint_and_escalates_or_sweeps_group`,
  `tty_fullscreen_pipe_holding_descendant_bounded_done`,
  `tty_fullscreen_idle_ctrl_c_exits_zero`,
  `tty_fullscreen_missing_manifest_fails_before_terminal`,
  `tty_fullscreen_renders_workspace_and_restores`,
  `tty_fullscreen_panic_restores_terminal`,
  `tty_fullscreen_draw_error_restores_terminal`,
  `tty_fullscreen_external_signals_idle_exit_one_and_restore`,
  `tty_fullscreen_external_sigterm_active_reaps_group`,
  `tty_fullscreen_worker_panic_cleans_group_and_stays_usable`,
  `tty_fullscreen_ui_panic_after_child_start_restores_and_kills_group`,
  `tty_fullscreen_continuous_output_stays_responsive`,
  `tty_fullscreen_navigates_help_and_resizes` for new mouse-disable/restore assertions/
  layout/outline row navigation/status wording; keep
  `tty_line_fallback_never_enters_alt_screen`,
  `tty_gating_matrix_disables_without_writes_and_stays_usable`,
  `tty_success_executes_and_streams_contract_events`,
  `tty_failure_keeps_tui_usable_and_quit_exits_zero`,
  `tty_large_task_log_streams_without_deadlock`, `tty_secret_output_stays_redacted`,
  `tty_child_crash_falls_back_and_stays_usable`,
  `tty_ctrl_c_cancels_reaps_and_stays_usable`,
  `tty_directed_sigterm_cancels_reaps_and_stays_usable`,
  `piped_tui_disables_execution_and_stays_usable` unchanged, and update
  `tty_wrapper_tui_enters_fullscreen` for new static help terms.
- Docs markers: preserve all existing `tui_view.rs` markers (`execution: enabled`,
  `execution: disabled (<reason>)`, `targets (`, `Targets (`, `--dry-run`, `stderr:`,
  `Client ordering`, `ratatui`, `alternate screen`, `Keybindings`, `--plain`,
  `./polyorch.sh tui`, tutorials markers) AND add new mouse/outline/tasks/palette/
  scrollbar/no-color/copy-paste markers listed in §8; `t2c_ide.rs` Client ordering
  `MCP < TUI < IDE` remains intact; preserve `./polyorch.sh cli -h` etc.
- PTY coordinate seam: integration test crate cannot import binary `pub(crate)`
  layout helpers; PTY tests compute expected 100x30 coordinates from this plan's fixed
  formulas (documented helper in `tests/tui_exec.rs`) and assert layout-related screen
  tokens first; unit tests in `src/tui_fullscreen.rs` own layout/hit-test seam. PTY
  SGR codes: left down `b=0`, drag `b=32` (M with motion), release `b=0` + `m`, wheel
  up `b=64`, wheel down `b=65`, coordinates 1-based. Keep existing PTY session helper
  `setsid`+`TIOCSCTTY`, fixed 100x30 winsize, termios baseline, Drop/timeout cleanup;
  no blind synchronization sleeps; run default parallel cargo test safe (debug helper
  `--test-threads=1` only).

### Planted-mutation negative proofs (each red then revert green; record in evidence)


Required in `docs/governance/d81-tui-evidence.md`: exactly **one defect + one named red
check** per proof (55 proofs; exact command/output snippets; no wildcard test names):

1. Omit mouse disable in normal restore -> `tty_fullscreen_restore_disables_all_mouse_modes` (normal case) red.
2. Omit mouse disable tokens in panic bytes -> `tty_fullscreen_restore_disables_all_mouse_modes` (panic case) red.
3. Emit mouse-disable bytes in `--no-mouse` panic -> `tty_fullscreen_no_mouse_panic_has_no_mouse_bytes` red.
4. `--no-mouse` ignored / enable_mouse called -> `tty_fullscreen_no_mouse_fallback` red.
5. Capture failure rollback skipped or fails startup -> `tty_fullscreen_mouse_capture_failure_falls_back` red.
6. Suspend uses `raise(SIGTSTP)`/wait loop (orphaned hang) -> `tty_fullscreen_suspend_resume_ctrl_z_and_sigtstp` red/timeout.
7. Suspend allowed while running -> `tty_fullscreen_suspend_running_refused` red.
8. Pending SIGTERM lost/re-install on resume -> `tty_fullscreen_suspend_resume_sigterm_while_stopped` red.
9. Suspend re-enter failure not reported/exit 1 -> `suspend_reenter_failure_reports_error_and_exits_one` red.
10. Outline click ignores scroll offset -> `outline_hit_test_respects_scroll_offset_and_expansion_and_expander` red.
11. Outline click ignores expander glyph -> `outline_hit_test_respects_scroll_offset_and_expansion_and_expander` red (expander case).
12. Reference jump/inert reference handling wrong -> `outline_reference_jump_and_inert_ref_status` red.
13. Reverse normalization drops `#verb` -> `reference_normalization_handles_verb_artifact_diamond_and_dedupe` red.
14. Reverse normalization drops artifact producer mapping -> `reference_normalization_handles_verb_artifact_diamond_and_dedupe` red (artifact case).
15. Reverse normalization dedupe/order wrong -> `reference_normalization_handles_verb_artifact_diamond_and_dedupe` red (dedupe/order case).
16. Bare id used for same target/task id collisions -> `workspace_snapshot_handles_target_task_same_id` red.
17. Task `b/t/p/c` allowed to execute -> `task_execution_request_and_disabled_target_verbs` red.
18. Task `r` uses wrong selector -> `task_execution_request_and_disabled_target_verbs` red (selector case).
19. Details dependents sourced from wrong place/missing -> `detail_lines_render_all_fields_with_dashes_for_absent` red.
20. Filter hides reference children -> `outline_filter_preserves_references_and_counts` red.
21. Filter counts/visible totals wrong -> `outline_filter_preserves_references_and_counts` red (count case).
22. Filter matches lazy-loaded adapter history -> `filter_matches_only_id_selector_kind_not_adapter` red.
23. Filter-mode mouse click/wheel wrong -> `filter_mouse_click_selects_and_wheel_scrolls_only` red.
24. Refresh loses node states -> `refresh_preserves_selection_states_logs_filter_expansion` red (states case).
25. Refresh loses filter query -> `refresh_preserves_selection_states_logs_filter_expansion` red (filter case).
26. Refresh loses expansion state -> `refresh_preserves_selection_states_logs_filter_expansion` red (expansion case).
27. Refresh allowed while running -> `refresh_refuses_while_running` red.
28. Refresh swaps model on graph error -> `refresh_keeps_old_model_on_graph_error` red.
29. Graph load failure drops TUI/no error event -> `graph_load_failure_keeps_tui_usable_and_logs_error` red.
30. Refresh writes workspace state -> `tty_fullscreen_filter_refresh_tasks` red.
31. Footer hints hidden by status -> `footer_status_and_hints_persist_together` red.
32. Mouse label not right-pinned/token fit broken -> `footer_mouse_label_pinned_and_hints_tokens_fit` red.
33. Log follow anchor drifts on append/evict -> `log_follow_paused_anchor_survives_append_eviction_and_resize` red.
34. Log scrollbar drag fails to pause/anchor -> `log_scrollbar_drag_sets_paused_anchor` red.
35. Log cache rewraps full log per draw -> `log_layout_cache_incremental_append_evict_and_zero_rewrap_per_draw` red.
36. Large-log draw budget exceeded -> `large_log_5000_lines_responsive_below_budget` red.
37. Scrollbar geometry offset/rounding wrong -> `scrollbar_geometry_thumb_track_drag_and_track_click` red.
38. Scrollbar click leaks to row selection -> `scrollbar_hit_priority_blocks_row_selection` red.
39. Scrollbar drag not cancelled on geometry/content change -> `scrollbar_drag_cancel_on_geometry_changes` red.
40. Modal click outside falls through -> `click_outside_modal_is_consumed_without_fallthrough` red.
41. Palette typing triggers global keys -> `palette_typing_does_not_trigger_global_keys` red.
42. Palette clean executes without confirmation -> `palette_clean_requires_confirmation_and_no_quit` red.
43. Palette confirm survives selection change -> `palette_confirm_cancels_on_selection_change` red.
44. Palette refresh leaves palette open -> `palette_refresh_closes_before_dispatch` red.
45. Palette click uses unfiltered rows -> `palette_click_executes_only_filtered_scrolled_rows` red.
46. Modal Ctrl-C/q/Ctrl-Z precedence wrong -> `modal_key_precedence_matrix` red.
47. NO_COLOR precedence wrong -> `color_enabled_precedence` red.
48. No-color styling wrong -> `draw_color_and_no_color_cells_and_tokens` red.
49. Prompt/filter/confirm sanitization omitted -> `modal_prompts_sanitize_control_and_bidi_input` red.
50. Doc marker removed -> `tui_contract_docs_match_implemented_markers` red.
51. Stale targets-only/TUI-thin wording added -> `docs_no_stale_targets_only_tui_wording` red.
52. Wrapper help term removed -> `scripts/check-entry.sh` contract check red.
53. Client ordering marker reordered -> `ide_adapter_emits_identical_read_only_query_envelopes` red.
54. `status.md` budget overflow: append 500 B -> `context-budget-check.py` red (7784+500>8000).
55. `AGENTS.md` budget overflow: append 500 B -> `context-budget-check.py` red (16317+500>16384).

## Implementation Tasks (ordered; TDD per task; DCO commits)

### Task 1: Flags, color policy, TerminalSession mouse lifecycle/fallback/panic/suspend

**Files:** `crates/polyorch-cli/src/main.rs`, `crates/polyorch-cli/src/tui_fullscreen.rs`,
`crates/polyorch-cli/src/tui_exec.rs` (child_args tests).

**Interfaces:** `Flags.no_mouse: bool`, `Flags.no_color: bool`; parse `--no-mouse`,
`--no-color`; `usage()` includes both; `color_enabled(flag_no_color: bool,
no_color_val: Option<&std::ffi::OsStr>) -> bool` (false if flag or non-empty env;
`var_os` reading); `TerminalOps::enable_mouse/disable_mouse`; exact capture sequences/
order in `RealOps` plus `PANIC_MOUSE` atomic; `TerminalSession::enter_with(ops,
mouse_requested)`, `mouse_enabled()`, `mouse_failed()`, harmonized restore order
(mouse_off, raw_off, cursor_off, alt_off, disarm); `emergency_restore` conditional
mouse bytes + `?25h?1049l`; debug failpoint `POLYORCH_TUI_TEST_MOUSE_FAIL=1` writes
`?1000h` then errors; suspend ownership seam: `event_loop` receives `&mut
TerminalSession<RealOps>` + `&mut SignalGuard` (or equivalent owned state handle) and a
`KeyOutcome::{Continue, Quit, Suspend}`/suspend-request atomic; idle suspend restores
session, `raise(SIGSTOP)`, checks pending `TERMINATE_REQUESTED` before re-entering
session with same mouse request, keeps SignalGuard installed untouched, refuses
suspend while running with status; expose test-only session re-enter closure/seam so
`suspend_reenter_failure_reports_error_and_exits_one` verifies sanitized error + exit 1;
keep D80 signal owner/failpoints and existing tests for panic/draw failpoints.

- [x] **Step 1:** Add failing unit tests (FakeOps mouse records/fail/partial/restore
  failure/no-mouse/order, color precedence with `OsStr`/non-UTF8, flag parsing/usage/
  child_args no-forward) and PTY tests (`tty_fullscreen_no_mouse_fallback`,
  `tty_fullscreen_no_mouse_panic_has_no_mouse_bytes`,
  `tty_fullscreen_mouse_capture_failure_falls_back`,
  `tty_fullscreen_restore_disables_all_mouse_modes` normal/panic/draw-error/external
  signals, `tty_fullscreen_suspend_resume_ctrl_z_and_sigtstp`,
  `tty_fullscreen_suspend_resume_sigterm_while_stopped`,
  `tty_fullscreen_suspend_running_refused`,
  `suspend_reenter_failure_reports_error_and_exits_one`); update existing session tests/FakeOps
  expectations to harmonized order. Expect compile/assertion red.
- [x] **Step 2:** Implement flags/usage/color helper, TerminalOps/RealOps sequences,
  session enter/restore/fallback, panic bytes, suspend/resume path, child_args coverage.
- [x] **Step 3:** Run `cargo fmt --all -- --check`,
  `cargo clippy -p polyorch-cli --all-targets --locked -- -D warnings`,
  `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests`,
  `cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1`; commit
  `feat(tui): add mouse session lifecycle and fallback flags`.

### Task 2: Workspace model, graph reverse edges, lazy describe, tasks, filter, refresh

**Files:** `crates/polyorch-cli/src/tui_fullscreen.rs`,
`crates/polyorch-cli/tests/tui_exec.rs`.

**Interfaces:** `NodeKind { Target, Task }`, `NodeKey { kind, id }`, `NodeState
{ Idle, Running, Ok, Failed }`, `NodeInfo`, `WorkspaceModel { nodes, sections,
dependents_direct, ... }`; `graph_edges_reverse` normalization helper (selector
normalization, artifact producer, direct dedupe/order, raw_refs); lazy `DetailsCache`
(cached errors retry only after refresh/clear); Details lines combine describe fields
with model direct `dependents`; deterministic filter matcher on id/selector/kind +
counts; refresh atomic swap/reconcile helper preserving selection/states/filter/
logs/expansion; `TuiExecRequest` task run selector; RunningJob target_index -> node_key;
initial selection rule; `App::load/list/graph` preflight; outline flatten/row model
(section/node/group/reference) and expansion state; describe error event generation.

- [x] **Step 1:** Add failing unit tests `workspace_snapshot_handles_target_task_same_id`,
  `reference_normalization_handles_verb_artifact_diamond_and_dedupe`,
  `outline_flatten_expand_collapse_section_and_group_rules`,
  `outline_filter_preserves_references_and_counts`, `filter_matches_only_id_selector_kind_not_adapter`,
  `outline_reference_jump_and_inert_ref_status`,
  `lazy_describe_cache_and_error_event`,
  `graph_load_failure_keeps_tui_usable_and_logs_error`,
  `detail_lines_render_all_fields_with_dashes_for_absent`,
  `task_execution_request_and_disabled_target_verbs`,
  `refresh_preserves_selection_states_logs_filter_expansion`,
  `refresh_refuses_while_running`, `refresh_keeps_old_model_on_graph_error`,
  `node_state_updates_by_key_when_filtered`,
  `task_run_uses_external_engine_cancel_reap`; add PTY fixture helper combining
  targets+tasks+artifact/diamond (`write_outline_workspace`) and tests
  `tty_fullscreen_workspace_outline_tasks`, `tty_fullscreen_filter_refresh_tasks`.
- [x] **Step 2:** Implement model/list+graph loading, lazy describe/cache/errors,
  filters/counts, references/jump, expansion, task execution mapping, refresh/reconcile.
- [x] **Step 3:** Run targeted unit/PTY tests + fmt/clippy; commit
  `feat(tui): add workspace outline model with tasks and references`.

### Task 3: Responsive layout, focus, styles/no-color, status/hints/help, dirty redraw

**Files:** `crates/polyorch-cli/src/tui_fullscreen.rs`,
`crates/polyorch-cli/tests/tui_exec.rs`.

**Interfaces:** `LayoutAreas`, `LayoutMode`, numeric thresholds from §4, saved inner/
scrollbar/popup/row rects and hit-test helpers; `Focus { Targets, Details, Logs }` with
Tab/BackTab/mouse; `StatusKind`, status lifetime/modal prompt/elapsed/force notice drawn
before exit; persistent status+hints footer contexts; `draw_help` scrollable/reflow +
outside-click consumed; color/no-color styles (`color_enabled` from Task 1); dirty
redraw loop; empty hints; preserve docs markers `Targets (`, `Events (N lines)`,
`Keybindings`.

- [x] **Step 1:** Add failing unit tests `layout_responsive_boundaries`,
  `focus_order_and_visible_fallback_all_modes`, `focus_title_prefix_and_style_cells`,
  `draw_color_and_no_color_cells_and_tokens`,
  `footer_status_and_hints_persist_together`,
  `status_lifetime_and_modal_prompt_priority`, `help_scrolls_resets_clamps_on_resize`,
  `empty_state_hints_for_targets_tasks_filter_and_events`,
  `dirty_draw_not_enabled_by_idle_poll`, `force_deadline_renders_notice_before_exit`;
  update layout/draw/navigation unit tests and PTY
  `tty_fullscreen_navigates_help_and_resizes`,
  `tty_fullscreen_focus_cycle_and_footer_hints`, and add PTY
  `tty_fullscreen_help_scroll_and_key_precedence` for Help scroll/reset/close/click-
  outside (Task 5 extends it with modal key precedence asserts).
- [x] **Step 2:** Implement layout/focus/render/styles/status/hints/help/dirty loop and
  feedback drawing before exits; update existing fullscreen PTY token expectations as
  listed in the existing-test section.
- [x] **Step 3:** Run targeted tests + fmt/clippy; commit
  `feat(tui): add responsive layout, focus, styles and status hints`.

### Task 4: Logs wrap/follow/cache, details scroll, scrollbars, mouse/wheel/click hit tests

**Files:** `crates/polyorch-cli/src/tui_fullscreen.rs`,
`crates/polyorch-cli/tests/tui_exec.rs` (and `Cargo.toml`/lock/license manifest only if
direct `unicode-width` is added).

**Interfaces:** `LogEntry/LogKind`, `wrap_line_display(width, wrap) -> Vec<String>`
(display-width edge rules pinned in tests), `LogLayout` per-line row-count cache,
paused anchor `{line_id,row_in_line}`, follow/paused/wrap indicators;
`Details` wrapped viewport scroll/clamp/reset; scrollbar geometry helpers/drag state
`ScrollDrag { pane, grab_offset }`; hit-test `LayoutAreas` outer/inner/scrollbar/expander
rects; mouse/wheel dispatch with modal/scrollbar priority; `--no-mouse` indicator
display with drag/click ignored; cancel drag on resize/help/palette/filter/suspend/
signal; out-of-range/non-left ignored; PTY coordinate helper constants for 100x30.

- [x] **Step 1:** Add failing unit tests `wrap_line_display_width_cjk_emoji_combining_and_edge_cases`,
  `log_layout_cache_incremental_append_evict_and_zero_rewrap_per_draw`,
  `log_follow_paused_anchor_survives_append_eviction_and_resize`,
  `log_wrap_toggle_clamps_anchor_and_indicators`,
  `details_scroll_wraps_clamps_and_resets_on_selection`,
  `large_log_5000_lines_responsive_below_budget`,
  `outline_hit_test_respects_scroll_offset_and_expansion_and_expander`,
  `scrollbar_geometry_thumb_track_drag_and_track_click`,
  `scrollbar_hit_priority_blocks_row_selection`,
  `scrollbar_drag_cancel_on_geometry_changes`,
  `wheel_scrolls_hovered_pane_without_focus_change`,
  `log_scrollbar_drag_sets_paused_anchor`,
  `palette_popup_geometry_hit_rects`,
  `out_of_range_and_non_left_mouse_ignored`; PTY
  `tty_fullscreen_outline_mouse_select_expand_reference`,
  `tty_fullscreen_mouse_wheel_and_scrollbar_drag_track_click`,
  `tty_fullscreen_no_mouse_scrollbar_indicator_and_drag_ignored`,
  `tty_fullscreen_log_follow_wrap_and_details_scroll`,
  update `tty_fullscreen_continuous_output_stays_responsive`.
- [x] **Step 2:** Implement log model/wrap/cache/anchor, details scroll, scrollbars/hit
  tests/drag/mouse dispatch; add direct unicode-width dep only if necessary (verify
  license manifest/self-tests); update existing log/layout unit tests.
- [x] **Step 3:** Run targeted tests + fmt/clippy; commit
  `feat(tui): add wrappable logs, details scroll and mouse scrollbars`.

### Task 5: Modal precedence, filter/help integration, Action Palette

**Files:** `crates/polyorch-cli/src/tui_fullscreen.rs`,
`crates/polyorch-cli/tests/tui_exec.rs`.

**Interfaces:** `InputMode { Normal, Filter, Help, Palette }` precedence table + Ctrl-C/
q/Ctrl-Z rules; live filter input (UTF-8/backspace/Ctrl-U/Enter/Esc/Up/Down); Help modal
scroll/close rules and copy-paste/no-color content; action registry with IDs/titles/
shortcuts/enable-result/run; palette query/filter/selection/clamp/confirm/no-results/
mouse filtered-scrolled row; clean two-step confirmation; no quit action; palette
dispatch for target/task build/test/pack/run/clean/cancel/refresh/filter/follow/wrap/
expand/collapse/help.

- [x] **Step 1:** Add failing unit tests `modal_key_precedence_matrix`,
  `filter_typing_includes_global_letters_and_updates_counts`,
  `action_registry_covers_initial_actions_and_disabled_reasons`,
  `palette_filter_select_execute_disabled_and_no_results`,
  `palette_clean_requires_confirmation_and_no_quit`,
  `palette_confirm_cancels_on_selection_change`,
  `palette_typing_does_not_trigger_global_keys`,
  `palette_refresh_closes_before_dispatch`,
  `palette_hit_test_uses_filtered_scrolled_rows`,
  `palette_click_executes_only_filtered_scrolled_rows`,
  `palette_popup_geometry_hit_rects`,
  `modal_prompts_sanitize_control_and_bidi_input`; PTY
  `tty_fullscreen_action_palette_keyboard_and_mouse`,
  `tty_fullscreen_filter_input_and_modal_keys`,
  update help/navigation PTY tests.
- [x] **Step 2:** Implement input-mode state machine/palette overlay/action registry/
  clean confirm/modal mouse dispatch; ensure actions call existing execution/refresh/
  scroll/view handlers only.
- [x] **Step 3:** Run targeted tests + fmt/clippy; commit
  `feat(tui): add filter, help and action palette modals`.

### Task 6: Docs/wrapper/READMEs/tutorials/plan/status/budgets, evidence + gates/lanes

**Files:** as listed in §8, plus `docs/governance/d81-tui-evidence.md`, plan checkboxes,
`.agents/memorys/status.md`, `.agents/memorys/decisions.md` D81 landed addendum,
`.agents/memorys/decisions/INDEX.md`, `AGENTS.md`, `docs/governance/CONTEXT-BUDGET.md`.

- [x] **Step 1:** Add failing doc/help contract assertions in `tui_view.rs` and
  `scripts/check-entry.sh` (markers/flags/tradeoff/ordering), update wrapper `tui_usage`
  and docs; verify `tui_view`/`t2c_ide`/`check-entry` red-before/green-after where
  applicable; remove stale targets-only full-screen wording in outline/architecture/
  modules/README/tutorials/next-gen PLAN/DESIGN as listed.
- [x] **Step 2:** Update decisions/status/budgets, compress existing hand-maintained
  prose before adding D81 lines per §8 targets (`status.md <=7900 B`, `AGENTS.md
  <=16350 B`, never edit generated regions), run `decisions_archive.py --write-index`,
  `context-budget-check.py --write`, `agents-cli.py sync` + checks; caps remain
  status <8000 B and AGENTS <=16384 B.
- [x] **Step 3:** Run all commands from the verification list; record results/counts in
  `docs/governance/d81-tui-evidence.md`.
- [x] **Step 4:** Run all 55 planted-mutation negative proofs (one defect + one named
  red check each; doc/help/ordering/status/AGENTS proofs separate); observe each red,
  revert, confirm green, record outputs in evidence.
- [x] **Step 5:** Stage only D81 changed paths and commit
  `docs(tui): document mouse, workspace outline and action palette` (DCO/C9).

## Verification Commands (final gate)

```bash
python3 scripts/check-docs-links.py --self-test && python3 scripts/check-docs-links.py
python3 scripts/ci/check-doc-examples.py --self-test && python3 scripts/ci/check-doc-examples.py
python3 scripts/check-conventions.py
python3 scripts/ci/dependency_license_manifest.py --self-test
python3 scripts/ci/check-licenses.py --self-test && python3 scripts/ci/check-licenses.py
python3 scripts/context-budget-check.py
python3 scripts/scripts_lint.py
bash scripts/check-entry.sh --self-test && bash scripts/check-entry.sh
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

## Definition of Done

- All Task 1-6 steps checked; B1-B9 matrix green with named tests/commands; existing
  D80 line/fullscreen/PTY/signal/secret/safety tests green after listed updates; no new
  `#[ignore]`; default parallel `cargo test --workspace --locked` passes.
- `docs/governance/d81-tui-evidence.md` contains exact commands, counts, six-lane
  results, known limits, exact test/negative-proof mapping (all 55 mutation proofs
  observed red then reverted green), and no unrun-command claims.
- fmt/clippy/check.sh strict (38 legs)/all six lanes pass on locked MSRV graph; budgets
  green; generated layers synced from sources; no gate weakened.
- Docs/wrapper/README/README_zh/outline/modules/architecture/PLAN/status/AGENTS/
  CONTEXT-BUDGET/plans index/decisions INDEX match implemented behavior; Client ordering
  MCP -> TUI -> IDE preserved; line-mode split documented truthfully.
- DCO-signed C9 commits; no push/public release/remote CI claim; known limits recorded:
  Linux x64 only, mouse capture copy/paste tradeoff (documented + `--no-mouse`), direct
  graph-edge `Used by` vs CLI transitive `dependents`, no arbitrary shell/palette
  parameters, setsid-escape `shortcut:` from D80, SIGSTOP uncatchable (Ctrl-Z/SIGTSTP
  controlled suspend supported).
