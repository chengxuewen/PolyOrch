# D81 TUI Usability, Mouse, and Unified Workspace Outline Plan

> **Status: adjudicated, pending implementation.** Scope was chosen by the user on
> 2026-12-23: implement P0 + P1, and adjudicate the four P2 candidates before coding.
> All four P2 candidates were then user-adjudicated one by one and are included in the
> initial implementation (see Adjudication Summary).

**Goal:** Upgrade the D80 full-screen TUI to a complete mouse + keyboard workbench:
reliable mouse capture with automatic/manual keyboard fallback, responsive layout,
visible focus/status/hints, draggable scrollbars, a unified Workspace Outline covering
Targets and Tasks with expandable `Needs`/`Used by` reference nodes, a lightweight
action palette, readable/wrappable logs, scrollable details, target/task filtering,
refresh, and clear execution/cancellation feedback -- while remaining a thin frontend
over the existing query/CLI engine.

**Architecture:** Extend `crates/polyorch-cli/src/tui_fullscreen.rs` (plus
`main.rs` flags and docs/tests). The workspace model generalizes from targets-only to
typed workspace nodes (`Target` and `Task`, with future artifact reference rows) built
from `query_data("list" | "describe" | "graph")`. A reverse-edge index derived from
`graph` supplies `dependents`/`Used by` for both node kinds without duplicating graph
or scheduling logic. `TerminalSession` adds mouse enable/disable with rollback,
automatic keyboard-only fallback when capture fails, and mouse-off sequences in every
normal/panic restore path. The event loop handles key, mouse, and resize events with
hit-testing against the last rendered layout. An action registry feeds both the
Action Palette and context hints/help.

**Scope:** P0 + P1 from the 2026-12-23 analysis plus all four P2 adjudications below.
Linux x64 tested platform; non-unix capture may compile as keyboard-only fallback.

## Adjudication Summary (user-adjudicated one by one, 2026-12-23)

| # | Decision | Ruling | Key note |
|---|---|---|---|
| 1 | Targets dependency presentation | **B** | VS Code CMake-style outline: top-level flat Targets/Tasks nodes with expandable `Needs` and `Used by` reference children; no forced single-parent dependency tree; multi-dependency edges are preserved as repeated reference rows. |
| 2 | Task selection/execution | **D** | Tasks are first-class in the initial implementation: unified Workspace Outline with `Targets (N)` and `Tasks (M)` sections; target keys `b/t/p/r/c`, task run via `r`; tasks are not deferred and not hidden in a separate tab. |
| 3 | Scrollbar and mouse drag | **B** | Visible 1-column scrollbars when overflowing + thumb drag + track-click jump + wheel/keyboard; `--no-mouse` disables drag/capture but keeps keyboard and position indication. |
| 4 | Action Palette | **B** | Lightweight context-aware, searchable action palette (`Ctrl-P` / `:`), keyboard + mouse, disabled-reason display; no arbitrary shell/parameters/full command center. |

No adjudication was skipped. Rejected alternatives: forced single-parent dependency
tree (Adjudication 1-C), mixed flat target/task list (2-B), non-interactive scrollbar
indicator (3-C), full command center with object search/parameters (4-C). No P2 item is
left open.

## UI and Interaction Contract

### Workspace Outline (left pane)

- Two top-level sections, each collapsible: `Targets (N)` and `Tasks (M)`.
- Every target/task node is selectable, filterable, mouse-clickable, and has a state:
  idle (no suffix), `[running]`, `[ok]`, `[failed]`.
- Every node can expand into reference children:
  - `Needs (K)`: outgoing dependencies from `describe`/config (`target:`, `task:`,
    `artifact:` refs kept visible).
  - `Used by (K)`: incoming/dependent references computed from `graph` edges
    (`dependents`); absent reference groups hide or show `(0)` collapsed.
- Multi-dependency/diamond graphs must show all incoming/outgoing edges; no node is
  forced to have one parent.
- Reference rows are links: selecting/clicking a reference resolves to that
  node if it exists in the outline (jump/select); artifact or external refs stay visible
  as inert reference text. Clicking an expander toggles expand/collapse.
- Keyboard: `j/k/↑/↓` move over visible outline rows; `→`/`Space`/`Enter` expand a
  node or follow a reference; `←` collapse; `PgUp/PgDn/Home/End` jump by page/first/last.
- Target actions: `b/t/p/r/c` build/test/pack/run/clean selected target.
- Task actions: `r` runs selected task (`run task:<id>`); `b/t/p/c` on a task show a
  clear unavailable status (e.g. `task supports run only (r)`) without executing.
- Details for selected target/task show: `selector`, `kind`, `adapter`, `needs`,
  `dependents`, `platforms`, `platformSet` (absent optional fields `-`); tasks show
  truthful `describe task:<id>` fields with absent values `-`.
- Filter `/` matches both target and task nodes (id/selector/adapter/kind/refs) and
  preserves reference structure; counts show e.g. `Targets (1/5)` when filtered.
- Refresh `F5`/`Ctrl-R`: reload list/describe/graph, preserve selection by target/task
  id when present, preserve logs/focus/filter/expansion where valid; read-only, errors
  shown as sanitized events/status. Refresh while execution is running is refused with
  status feedback.

### Mouse Support and Fallback

- Mouse capture is enabled only in full-screen TUI when `--no-mouse` is not set.
- Modes displayed in header/footer: `mouse:on`, `mouse:off (--no-mouse)`,
  `mouse:unavailable (keys)`.
- If capture enable fails after raw/alternate setup: do not fail startup; clean up any
  partial capture, show `mouse unavailable; keyboard only` (and `mouse:unavailable`),
  continue keyboard-only. `--no-mouse` never emits mouse-enable sequences and is not
  forwarded to child processes.
- Mouse operations (all have keyboard equivalents):
  - Left click Targets/Tasks/Details/Events pane: set focus and, on a node row, select
    the row (outline click respects current scroll offset and expansion).
  - Left click expand/collapse glyph: toggle node children.
  - Left click reference row: jump/select referenced node (or status for inert ref).
  - Wheel over Targets/Tasks: move selection by 1 visible node; wheel over Details:
    scroll wrapped detail rows; wheel over Events: scroll log visual rows (3 rows/notch),
    pausing follow on upward scroll; wheel over Help/Palette/popup: scroll that modal.
  - Scrollbar: 1 column drawn on the right of overflowing outline/details/events panes;
    track click jumps proportionally; dragging thumb (down/drag/up) updates offset;
    `--no-mouse` keeps indicator visible but ignores drag/click.
  - Click outside Help/Palette closes it; clicking inside does not close; click on
    palette row executes that action; mouse wheel scrolls palette list.
- `--no-color` and `NO_COLOR` degrade to symbol/attribute-only styling; focused pane has
  title prefix `▸` and highlighted border; selected row reversed/bold; states colored
  running=yellow, ok=green, failed=red; event error/diagnostic/failed=red, stderr=yellow,
  success=green.

### Layout, Footer, Details, Logs, Feedback

- Responsive layout: wide (`width >= 96`, body height >= 6) columns
  `Targets/Workspace 24%`, `Details 33%`, `Events 43%`; medium (`64..95`) compact
  columns; narrow (`<64`, body height >=9) stacked rows; very small body height shows
  focused pane only (`Single`) with `Tab` switching. Header 3/2/1 rows depending on
  height; footer always 2 rows when height permits: persistent status row + persistent
  context key hint row (tiny heights collapse safely). `Rect(0,0,0,0)` and `1x1` safe.
- Status feedback: immediate `cancelling <verb> <selector>` on `x`/Ctrl-C, `(will quit
  after cleanup)` for `q` during run, elapsed `running ... (Ns)`, force-deadline
  message, success/error colors; completed status remains visible while hints remain
  visible on the second footer row. Empty states include hints (`no targets (add
  [targets.<id>])`, `no events yet - press ? for keys, b builds selected target`).
- Details scroll: wrapped lines, `j/k`, `PgUp/PgDn`, `Home/End`, wheel, drag scrollbar;
  no clipping without scroll; scroll resets on selection change.
- Logs: wrap toggle `w` (default wrap on); `f`/`End` follow, manual upward scroll pauses
  follow without view drift as new logs arrive; `Home` top, `PgUp/PgDn` by page; follow
  and wrap indicators in Events title (`[follow]`, `[paused]`, `[wrap]`, `[nowrap]`);
  event log remains sanitized and bounded (5000 lines/8 MiB, 256 drain cap).
- Help (`?`): scrollable overlay (`j/k/PgUp/PgDn/wheel`), compact/reflowed by width,
  includes mouse bindings, `--no-mouse`/fallback, outline/tasks/reference keys, palette,
  filter/refresh/follow/wrap/cancel/quit and thin-frontend/line-mode notes; `?`/`Esc` or
  click outside closes; title contains `Keybindings`.

### Action Palette (lightweight)

- Open with `Ctrl-P` or `:`; modal input captures all printable keys (typing `q/j/r`
  must not trigger global actions); `Esc` closes; `Enter` runs selected action; `↑/↓`
  or `j/k` select (vim keys allowed while palette open? Use arrows/j/k in menu but
  typing in search filters; define: palette has search field active; up/down arrows
  navigate; `Enter` execute; `Esc` close; printable keys filter; mouse click row
  executes; wheel scrolls).
- Context-aware action registry with stable action id, title, shortcut, enabled reason,
  handler. Initial actions: build/test/pack/run/clean selected target (disabled with
  reason for task/ref/ineligible context), run selected task, cancel active run,
  refresh workspace, filter outline, toggle log follow, toggle log wrap, expand/collapse
  outline node/all, show help, quit. No arbitrary shell/chat/markdown/parameter editor.
- Palette row shows title, shortcut hint, disabled reason; filtered by typed query;
  no results state; mouse/keys parity; `--no-mouse` works with keyboard.

### Non-goals (this plan)

- No dependency scheduler/engine changes; no duplicate execution/secret logic; no
  credentials; no task cache/CAS/Bundle/Web/IDE/chat/server/client/mouse-only features.
- No full command center with target/task search/parameters/preview/history
  (Adjudication 4-C rejected), no forced single-parent dependency tree (1-C rejected),
  no mixed flat target/task list (2-B rejected), no non-interactive fake scrollbar (3-C).
- No P2-only extras beyond the four adjudicated items; no non-Linux platform claim.

## Files and Interfaces

- Modify `crates/polyorch-cli/src/main.rs`: `Flags.no_mouse`, `Flags.no_color`,
  `--no-mouse`/`--no-color` parsing/usage; keep child forwarding unchanged (never
  forward TUI-only flags).
- Modify `crates/polyorch-cli/src/tui_fullscreen.rs`: TerminalOps mouse enable/disable,
  session fallback/panic restore sequences; typed workspace outline model/edges/tasks;
  layout/panes/footer/help/palette/scrollbars; key/mouse handlers; action registry;
  filtering/refresh/log wrap/follow/details/status feedback; tests.
- Modify `crates/polyorch-cli/src/tui_exec.rs`: only `child_args`/flag tests if needed;
  execution behavior stays existing engine.
- Modify `crates/polyorch-cli/tests/tui_exec.rs`: PTY SGR mouse click/wheel/drag/help/
  palette/no-mouse/capture-failure tests; tasks/outline/references/filter/refresh/
  scrollbar/status/layout tests; keep line-mode tests.
- Modify `crates/polyorch-cli/tests/tui_view.rs`: updated doc markers including mouse,
  Workspace Outline, Tasks, Action Palette, scrollbar, `--no-mouse`.
- Modify docs/wrapper: `polyorch.sh` (`tui_usage`), `scripts/check-entry.sh`,
  `docs/derived/cli.md`, `docs/tutorials.md`, `docs/derived/outline.md`,
  `docs/architecture.md`, `docs/modules/05-surface-inventory.md`, README/README_zh,
  examples READMEs, plan index, next-gen PLAN/T2B-9 as needed; status/AGENTS budgets;
  `docs/governance/d81-tui-evidence.md`.

## Automated Test & Acceptance Matrix

| ID | Acceptance | Automated evidence | Task |
|---|---|---|---|
| B1 | Mouse capture/restore/fallback: enable only when requested, disable on normal/signal/panic/draw-error/partial-init; `--no-mouse` emits no enable sequence and child_args never forwards it; capture failure keeps full-screen keyboard mode `mouse:unavailable` | FakeOps session unit tests (enable/disable order, fail at mouse_on continues); PTY panic/restore raw includes `?1000l`; `tty_fullscreen_no_mouse_fallback`; `run_stream`/child_args flag tests | 1 |
| B2 | Mouse interactions: click outline node selects/focuses with scroll offset/expanded rows; click expander toggles; reference click jumps; click pane focus; wheel scrolls Targets/Details/Events; help/palette click outside; palette row click executes | Unit hit-test tests with layout rects + TestBackend; PTY SGR sequences for click/wheel/help/palette | 2 |
| B3 | Visible scrollbars + thumb drag + track click on overflowing Targets/Details/Events; keyboard/wheel unaffected; `--no-mouse` shows indicator but ignores drag | Pure scrollbar geometry/offset tests; PTY drag and track-click tests; scrollbar hidden when content fits | 2 |
| B4 | Unified Workspace Outline: Targets + Tasks sections, task run vs target keys, multi-needs/multi-dependents diamond graph, references expand/collapse/follow/jump, task details, filtering/refresh, selection identity | App/outline unit tests for flatten/expand/filter/refs/task actions; `query_data`-backed workspace PTY tests with tasks+targets; `tty_fullscreen_workspace_outline_tasks` | 3 |
| B5 | Layout/focus/footer/styles: 120x40 columns, 80x24 compact, 60x18 rows, 40x10/1x1/0x0 safe; focused title `▸`; persistent status + hint rows; colors/no-color; selected/state/event styling; details/logs scroll/wrap/follow no drift | Layout unit tests/TestBackend snapshots; PTY resize test; footer-hints-with-status unit/PTY; style cell assertions | 4 |
| B6 | Keyboard/filter/refresh/feedback: `/` types without global q/j/r; Enter apply/Esc clear; F5/Ctrl-R refresh preserves selection/logs; immediate cancelling/elapsed/force/quit feedback; task verb disabled reason | Unit key-state tests; PTY filter/refresh/cancel status tests | 3,4 |
| B7 | Action Palette: `Ctrl-P`/`:` open/filter/select/execute/cancel; typing doesn't trigger global keys; disabled reasons; mouse click/wheel/outside; `--no-mouse` | Unit action registry/filter tests; PTY palette test | 5 |
| B8 | Docs/wrapper/help/README/budget/evidence: all new markers, static `tui -h` mentions mouse/`--no-mouse`/tasks/outline/scroll/palette, Client ordering preserved, status/AGENTS caps, evidence with negative proofs | `tui_view`/`t2c_ide`, `check-entry`, docs links/examples/conventions, context budget, evidence file | 6 |
| B9 | Full repo gates and six lanes pass; existing line/`--plain`/PTY/signal/secret/safety tests stay green; no new `#[ignore]` | fmt/clippy/`cargo test --workspace --locked`/`check.sh --strict`/six lanes; `docs/governance/d81-tui-evidence.md` | 6 |

### Test determinism and negative-proof rules

- PTY mouse events use SGR encoding (`CSI < b ; col ; row M/m`), coordinates computed
  from deterministic fixed 100x30 winsize and layout rects; drag sequences include
  Down/Drag/Up; no blind sleeps (wait on screen tokens/files/deadline/Drop cleanup);
  capture/termios/mouse-off restored assertions on every path.
- Unit tests never rely on global mouse/terminal state; FakeOps seam covers capture
  failure/partial cleanup; TestBackend tests hit-test pure layout and style cells.
- Required planted-mutation negative proofs recorded in evidence: (a) omit mouse-off
  on restore -> restore test red; (b) `--no-mouse` ignored / enable called -> fallback
  test red; (c) click target row ignores scroll offset -> mouse click test red; (d)
  task node accepts build key or task run missing -> task test red; (e) footer hides
  hints when status nonempty -> hint persistence test red; (f) upward wheel doesn't
  pause follow/view drifts -> log follow test red; (g) scrollbar drag sets wrong offset
  / track click ignored -> scrollbar test red; (h) palette typing triggers global keys
  -> palette test red; (i) outline drops multi-dependency edge or misses dependents ->
  diamond graph test red. Each red observed then reverted green.

## Implementation Tasks (pending)

- [ ] **Task 1: Flags, TerminalSession mouse lifecycle, capture fallback/restore**
- [ ] **Task 2: Typed workspace model (Targets+Tasks), graph reverse edges, outline expansion/filter/refresh**
- [ ] **Task 3: Responsive layout, footer/status/hints, focus/styles/colors, details/log wrap/follow, scrollbars + mouse drag/wheel/click**
- [ ] **Task 4: Keyboard/mouse interaction parity, task verbs, execution/cancel/quit/elapsed feedback, help rewrite**
- [ ] **Task 5: Action Palette registry/overlay and execution**
- [ ] **Task 6: Docs/wrapper/READMEs/tutorials/plan index/status/budgets, D81 evidence + negative proofs, full gates/lanes**

## Definition of Done

- All tasks checked; B1-B9 green under default parallel `cargo test --workspace --locked`.
- Every B1-B9 row has recorded commands/results and all required negative proofs observed
  red then green in `docs/governance/d81-tui-evidence.md`.
- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D
  warnings`, `bash scripts/check.sh --strict` (38 legs), and all six lanes pass on the
  locked MSRV graph; docs budgets and generated layers synchronized; no gate weakened.
- No push/public release/remote CI claim; limitations recorded honestly (Linux x64,
  mouse capture tradeoff mitigated by `--no-mouse`, no arbitrary shell/chat, setsid
  descendant `shortcut:` limitation from D80 retained).
