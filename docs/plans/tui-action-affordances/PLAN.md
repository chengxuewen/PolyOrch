# TUI Action Affordances and Footer Redesign Plan

> **Status: implemented locally 2026-12-23 (adjudication closed 3/3 by user one by one;
> implementation approved and landed).** No execution-engine, query-contract,
> action-set, or line-mode behavior change. No push/public release/remote CI claim.

## Goal

Make TUI actions readable and discoverable without losing keyboard speed. Replace the
dense raw-key footer cluster (`b/t/p/r/c run`, `r task`) with contextual action-name
hints, keep single-letter shortcuts as expert accelerators, and add an explicit mouse
path through the existing action registry and Action Palette.

## Constraints and Boundaries

- Existing action registry (`ACTIONS` in `crates/polyorch-cli/src/tui_fullscreen.rs`) is
  the single action source for footer, help, Action Palette, and any future action menu.
- No new execution verbs/actions, no arbitrary shell, no duplicate engine or credentials;
  `--no-mouse`, `NO_COLOR`, copy-paste bypass guidance, disabled-action reasons, and
  `clean` confirmation remain intact.
- Left click keeps its current outline semantics: select/expand/jump references. Mouse
  actions must have keyboard equivalents; no reliance on hover or double-click timing.
- Exact per-focus hint list and compact-width trimming order are implementation details
  to be specified with tests before coding.

## Adjudication Results (user-adjudicated one by one, 2026-12-23)

| # | Decision | Key note |
|---|---|---|
| 1 | **C** -- hybrid action-centric model | Keep `b/t/p/r/c` as accelerators; readable contextual footer; Action Palette/context entry; explicit mouse entry; one action registry |
| 2 | **A** -- contextual 3-5 action hints | Show 3-5 high-frequency actions per focus with action name first and key after; full list stays in `?` and Action Palette; narrow layout trims by priority |
| 3 | **A** -- clickable footer actions + Actions palette entry | Footer action hints are clickable and a visible clickable `Actions`/`Ctrl-P` entry opens the context-aware Action Palette (rows already clickable); no direct left-click execution |

### Decision 1: Hybrid Action-Centric Model (C)

- Retain single-letter shortcuts as expert accelerators rather than removing them.
- Footer, `?` help, Action Palette, and future action menu derive from the same action
  registry to avoid drift.
- Mouse is an optional parity layer, not the sole path; `--no-mouse` remains fully usable.

### Decision 2: Contextual 3-5 Action Hints (A)

- Footer shows 3-5 readable actions for the focused pane (action name first, key second),
  not a raw key cluster or full cheat sheet.
- Full action list remains in `?` help and Action Palette; compact/narrow widths drop
  lower-priority hints instead of overflowing.

### Decision 3: Clickable Footer Actions + Actions Palette Entry (A)

- Footer action hints are clickable with mouse hit regions mapped to the same action
  dispatch (disabled reasons and `clean` confirmation preserved).
- A visible clickable `Actions` / `Ctrl-P` entry opens the context-aware Action Palette;
  existing palette row clicks remain supported.
- Left click on outline rows keeps selection/expand/jump behavior; no direct execution on
  left click or double-click.

## Implementation (2026-12-23)

- `ActionDef` carries `footer_label`; footer hints, palette shortcuts, and help use the
  same `ACTIONS` registry.
- Footer renders 3-5 contextual hints per focus with action name first (for example
  `Build b`, `Test t`, `Run r`, `Filter /`, `Actions Ctrl-P`, `Follow f`, `Wrap w`,
  `Cancel x`); `?`/Action Palette retain the full list; compact widths trim lower-priority
  optional hints while keeping `Tab`, `Actions`, `? help`, `q quit`.
- Footer renders hit regions (`FooterHit`); underlined clickable action hints and the
  `Actions` entry dispatch through existing enable/dispatch rules. Left-click outline
  semantics, disabled action reasons, clean confirmation, `--no-mouse`, line mode, and
  scrollbar behavior are unchanged.
- Action Palette orders context actions first: target actions already first for targets,
  `Run task` first for tasks, read-only actions (`Refresh`/`Filter`/`Help`) first for
  config/section/reference selections, and `Cancel execution` first while a job runs;
  query filtering and click-row selection are unchanged.
- Tests: `footer_shows_action_names_and_clickable_hits`,
  `footer_click_dispatches_actions_and_opens_palette`,
  `palette_orders_context_actions_first`, updated
  `tty_fullscreen_focus_cycle_and_footer_hints`,
  `tty_fullscreen_footer_mouse_click_actions_and_filter`, docs marker assertions in
  `tui_view`.

## Verification

- `cargo test --workspace --locked` -> rc=0; 50 result groups, 439 passed, 0 failed,
  0 ignored.
- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --locked -- -D
  warnings` -> PASS.
- `bash scripts/check.sh --strict` -> ok=38 skip=0 optional_skip=0 fail=0; docs
  links/doc examples/schema/golden/diagnostics/context budget PASS.
- Six lanes (`bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}`)
  -> PASS locally.
- Planted single-defect negative proofs observed red then reverted green:
  - disable footer click dispatch -> `footer_click_dispatches_actions_and_opens_palette`
    red (101 -> 0);
  - neutralize palette context priority -> `palette_orders_context_actions_first` red
    (101 -> 0);
  - remove `Actions Ctrl-P` docs marker -> `tui_view
    tui_contract_docs_match_implemented_markers` red (101 -> 0).

## Deferred / Open Items

- **Right-click context menu** (Adjudication 3 option B): not chosen; may be added later
  as an optional enhancement reusing the same action registry.
- **Double-click / hover inline row buttons** (Adjudication 3 option C): rejected as
  primary interaction due to terminal/tmux variability and misclick risk.
- **Custom keymap/remapping**: not adjudicated; current `b/t/p/r/c` bindings remain.
- **Per-focus hint priority lists, compact truncation order, clickable hint styling, and
  implementation task/test breakdown**: TBD before code; require explicit implementation
  approval.

## Sources

- Repo: `crates/polyorch-cli/src/tui_fullscreen.rs` (`ACTIONS` registry, footer token
  plan, Action Palette, mouse handling, help content).
- Community research recorded in the 2026-12-23 adjudication discussion: lazygit (per-pane
  hints, `?` full help), k9s (context key hints, `?`, opt-in mouse), btop (clickable
  highlighted buttons/scroll), Textual (Ctrl+P command palette), frg (clickable footer
  hints + command palette), plus terminal context-menu/double-click examples; live-web
  search snippets only (full pages not fetched).
