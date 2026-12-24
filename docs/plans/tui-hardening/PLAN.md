# TUI Hardening Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use parallel-subagent-delivery (recommended, for multi-task dispatch) or executing-plans (inline) to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fix the TUI correctness, layout, modal, capability, execution, editing, security, and evidence defects found by the 2026-12-24 five-role review while keeping the fixed semantic IDE shell and thin-frontend boundary.

**Architecture:** Extract one action/verb registry module and one guarded dispatch path for keys, palette, footer, action bars, and tree actions; make target capability tri-state and fail closed; repair layout fallback and geometry; harden modal, stream, editor, and filesystem boundaries; then split the terminal module and move inline tests without behavior change.

**Tech Stack:** Rust 2021/MSRV 1.85, existing `ratatui 0.29`/`crossterm 0.28.1`, existing `polyorch-core::fs::FsRoot`, `unicode-width 0.2`; no new crate; no config/lock schema change.

**Spec:** [`./DESIGN.md`](./DESIGN.md) (D93 adjudications R1-R12 and exact behavioral contracts).

## Adjudication Walkthrough Results (2026-12-24, user-adjudicated one by one)

| # | Ruling | Key note |
|---|---|---|
| 1 | **B** | Add `view.focus_files` action reachable from footer/palette mouse; Ide expands collapsed Files; fallback opens full-body Files; no new shortcut; Tab order Workspace -> Files -> Main -> Logs. |
| 2 | **B** | Files rows mark read-only/unwritable files `[ro]`; `files.edit`/`main.edit` enablement returns `action disabled: file is read-only`; `EditSession::open` remains final guard. |
| 3 | **B** | NewFile prompt submit checks `stat_strict` existence and shows `file already exists` error in prompt; first save exclusive create remains final TOCTOU guard; update existing duplicate-draft test. |
| 4 | **A** | Unsaved modal buttons adapt: full `[ Save ]  [ Discard ]  [ Cancel ]` at inner width >=33, compact `[Save] [Discard] [Cancel]` at 27-32, text-only keyboard hint below 27; per-frame hit rects; only Unsaved uses three buttons. |
| 5 | **A** | Precise stream/cancel/idle tests in-process (fake reader/child, unit worker); PTY only observable behavior; force order abort -> drop receiver -> join; no product debug subcommand. |
| 6 | **C** | Refresh computes a batch target-capability map from one loaded config via internal helper (no query schema change); selected details still use describe; define cached-Err retry. |
| 7 | **B** | Linux strict parent-dir fsync with `fchmod` before `sync_all`; `EINVAL/ENOTSUP/EOPNOTSUPP` degrade as unsupported FS; other errors fail; `EditSession::save` reconciles post-rename fsync failure; failpoint/spy tests. |
| 8 | **B** | Split Task 1 into 1a (registry/verb/list + dispatch + shared surfaces + Clean) and 1b (key map/modifiers/modal discipline), each independently green and committed. |

> **Status of this revision:** the eight adjudications above are recorded; the
> earlier five-role plan review findings (test-fixture migration matrix, exact
> key-to-action mapping, per-file commands, fsync failpoint, docs/Orca/D92
> wording, full negative-proof matrix, and Task 1a/1b split) still require a
> plan-text revision before implementation. No item was skipped; implementation
> has not started.

### User-Adjudicated Walkthrough Round 2 (2026-12-24, user-adjudicated one by one)

| # | Ruling | Key note |
|---|---|---|
| 1 | **C** | Protected path precedence: protected paths report `action disabled: protected state directory is read-only`; ordinary `mode & 0o222 == 0` files report `action disabled: file is read-only`; both use `[ro]` and keep `EditSession::open` as final guard. |
| 2 | **A** | Add strict existence helper in core: explicit Missing allows draft, Exists reports `file already exists`, other stat/check errors report `cannot check file: <reason>` and keep prompt open; first save exclusive create remains TOCTOU guard. |
| 3 | **A** | Unsaved modal widths corrected: full `[ Save ]  [ Discard ]  [ Cancel ]` at >=33; single-space compact `[Save] [Discard] [Cancel]` = 25 cols at 25-32; text-only keyboard hint below 25. Supersedes Round 1 item 4 27-32/<27 numbers. |
| 4 | **A** | App holds one `capabilities: HashMap<NodeKey, TargetCapability>` enablement source; refresh fills it via one-config batch helper; successful selected `describe` updates the same map; Unknown/cached Err retries only on explicit selection/refresh once; `DescribeInfo` no longer decides enablement. |
| 5 | **B** | Core write/create return `WriteOutcome::{Synced, DurabilityUnsupported, DurabilityUnconfirmed}`; `Err` means not committed; committed new file is not unlinked on unconfirmed durability; `EditSession::save` reconciles saved state and status for all three outcomes; failpoint tests cover each. |
| 6 | **C** | Task 1b owns only Normal key map/modifiers/action routing; Task 4 owns all Confirm/Prompt keys + modal rendering/buttons/errors. Supersedes Round 1 item 8 wording that put modal discipline in 1b. |
| 7 | **A** | Fallback full-body Files keeps existing Esc filter/status semantics; fallback footer has clickable `Files`/`Back` toggle (via `view.focus_files`) switching between Files and previous pane; palette row remains reachable. |
| 8 | **A** | Extract internal `StreamSource`/stream-event abstraction (`Data/Eof/Pending/Err`) with production fd+poll wrapper; scripted in-process tests drive `read_bounded_lines` and worker loop; keep PTY tests for observable behavior only. |

> **Open items before implementation (re-review disposition):** task bodies still
> require the full revision pass: fold both walkthrough rounds into task YAML/
> steps, add the test-fixture migration matrix for capability/disabled/0444/undo/
> layout/PTY tests, exact Normal key-to-action map (`r` target/task duality,
> outline action selection), `view.focus_files` 36th action/footer toggle and
> Esc semantics, Task 2 batch helper/interface/cached-Err retry, Task 4 modal
> key+geometry ownership, Task 5 StreamSource seam/in-process tests and force
> order, Task 6 width call graph/CRLF/read-only,[ro] tests, Task 7 WriteOutcome/
> fsync failpoint/`create_file_exclusive` no-unlink-on-unconfirmed, per-directory
> protected-scan truncation fail-closed, Task 8 exact marker/URL-pin/Orca/selector-
> scope/D92 clarification, Task 10 complete negative-proof matrix; real Orca GUI
> acceptance remains open. No adjudication item was skipped.

## Global Constraints

- Branch `next`; no push, public tag/release, or remote CI claim; commits use `git commit -s` and C9 shape `type(scope): lowercase imperative`, subject <=72 chars, bullets <=72 chars; artifacts are English (C4).
- TUI stays a thin frontend over `query_data` and the existing CLI execution engine; launches only the current `polyorch`; no arbitrary shell or external `$EDITOR`; no duplicate scheduler/credentials/redaction.
- All workspace reads/writes go through strict `FsRoot` primitives; no `std::fs` writes in TUI production code; default read-only (`edit_enabled=false`, `show_all=false`); `--plain`/non-TTY/disabled/`--no-mouse`/`--no-color` parity preserved; no new `#[ignore]`.
- No new dependency; no config/lock/schema shape change in this plan; query schema keeps the additive optional `verbs` field.
- Layout: Ide iff `w>=100 && body_h>=18`; existing Ide ratios; fallback Stacked iff `w<64 && body_h>=12`, otherwise Compact (`w>=64`) or Single; fallback adds Files as fourth full-body focus view; fallback ignores collapse/zoom controls.
- Test commands (bin-only crate): unit `cargo test --locked -p polyorch-cli --bin polyorch <filter> -- --test-threads=1`; integration `cargo test --locked -p polyorch-cli --test tui_exec <filter> -- --test-threads=1`; core `cargo test --locked -p polyorch-core --lib <filter> -- --test-threads=1`. Never use `--lib` for `polyorch-cli`.
- Verification after every task: the task's narrow tests; final gate `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, `bash scripts/check.sh --strict`, six `scripts/ci/run-lane.sh` lanes, and rebuild `target/debug/polyorch`.
- Modified generated-layer rule: edit `.agents/` only; run `decisions_archive.py --write-index`, `context-budget-check.py --write`, and `agents-cli.py sync` if `.agents` changes. Never hand-edit generated files.

## Review Focus

1. **Modifier-held keys/modal variants:** a user holding Ctrl/Alt while pressing a bare command must never build, clear logs, fold, quit, save, or discard; Confirm/Prompt keys must not accept undocumented modifier variants.
2. **Unknown capability and refresh:** a target whose `describe` failed, was omitted, or was cleared by refresh must never show/execute verbs as supported; every surface must show `action disabled: target capability unknown (describe unavailable)`.
3. **Narrow/tiny geometry and retained state:** 80x24/60x14/tiny terminals must keep Files reachable, avoid overlapping pane hit rects, show prompt errors, and let Enter/Space activate rows when Ide collapse/zoom state was retained.
4. **Stream/cancel edge cases:** a final unterminated child line appears once; closed child pipes do not spin; saturated UI channels do not deadlock force-cancel; draw/poll errors sweep the child group.
5. **Edit/file boundary:** oversize edits cannot self-conflict on save, read-only/symlink/other/protected rows are refused identically from keys and palette, CRLF preview is clean, exact-width cursor is visible, and undo/Tab grouping is predictable.

## File Structure

- Create `crates/polyorch-cli/src/tui_action.rs`: action registry, verb descriptor, target capability type/reasons.
- Create `crates/polyorch-cli/src/tui_terminal.rs`: terminal ops/session, panic hook, signal/suspend helpers.
- Create `crates/polyorch-cli/src/tui_fullscreen/tests.rs`: moved inline fullscreen tests.
- Modify `crates/polyorch-cli/src/tui_fullscreen.rs`, `tui_layout.rs`, `tui_files.rs`, `tui_edit.rs`, `tui_exec.rs`, `tui.rs`, and `main.rs` (`mod tui_action; mod tui_terminal;` and describe projection if needed).
- Modify `crates/polyorch-cli/tests/tui_exec.rs`, `crates/polyorch-cli/tests/tui_view.rs`, `crates/polyorch-core/src/fs.rs`.
- Modify `polyorch.sh`, `scripts/check-entry.sh`, `docs/derived/cli.md`, `docs/tutorials.md`, `docs/plans/tui-ide-layout/DESIGN.md`, `docs/plans/tui-ide-layout/PLAN.md`, `docs/governance/tui-ide-layout-evidence.md`, `docs/plans/README.md`, and create `docs/governance/tui-hardening-evidence.md`.
- No changes to adapters/providers/config/lock schemas/line-mode contract beyond the existing optional `verbs` documentation.

---

### Task 1: Action/verb engine, modifier discipline, and Clean confirmation

**Files:**
- Create: `crates/polyorch-cli/src/tui_action.rs`
- Modify: `crates/polyorch-cli/src/main.rs` (`mod tui_action;`)
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (remove duplicated `ACTIONS`, `TARGET_ACTION_IDS`, `target_action_verb`, reason helper; add `dispatch_action`/`execute_action`; route key/palette/footer/action-bar/tree through it; modifier gate)
- Test: `crates/polyorch-cli/src/tui_fullscreen.rs` inline tests at this stage (moved in Task 9); `crates/polyorch-cli/tests/tui_exec.rs` only if PTY expectations change

**Interfaces:**
- Consumes existing `App`, `palette_action_enabled`, `request_execution`, `dispatch_palette_action`, `dispatch_details_action`, `activate_footer_action`, `outline_click`, `ConfirmKind`.
- Produces in `tui_action.rs`: `struct ActionDef { id: &'static str, title: &'static str, shortcut: Option<&'static str>, footer_label: &'static str }`; `struct TargetVerbDef { verb: &'static str, action_id: &'static str, shortcut: &'static str, footer_label: &'static str }`; `static ACTIONS`; `static TARGET_VERBS`; `fn action_def(id: &str) -> Option<ActionDef>`; `fn target_action_verb(id: &str) -> Option<&'static str>`; `fn target_unsupported_verb_reason(verb: &str) -> &'static str`; `fn target_action_ids() -> &'static [&'static str]`.
- Produces on `App`: `fn dispatch_action(&mut self, action_id: &'static str, flags: &Flags, now_ms: u64) -> KeyOutcome` (enablement -> `action disabled: <reason>` status -> Clean confirmation or `execute_action`); `fn execute_action(&mut self, action_id: &'static str, flags: &Flags, now_ms: u64)` (post-confirm dispatch); `fn bare_key_allowed(key: &KeyEvent) -> bool` (no CONTROL/ALT).

- [ ] **Step 1: Write failing tests**

Add/update tests in `tui_fullscreen.rs`:
- `ide_ctrl_modified_bare_keys_do_not_dispatch`: with a target selected, send `Ctrl-B`, `Ctrl-T`, `Ctrl-P`(palette is explicit), `Ctrl-L`, `Ctrl-H`, `Ctrl-Q`; assert `running.is_none()`, no log clear, no fold change, `KeyOutcome::Continue` for Ctrl-Q; `Ctrl-B` does not start `build`.
- `ide_direct_c_clean_requires_confirmation`: press `c`; assert `confirm == Some(ConfirmKind::Clean { .. })` and `running.is_none()`; cancel with Esc; press Enter on it? Add second assertion: confirm via `handle_confirm_key(Enter)` starts `clean`.
- `ide_all_clean_surfaces_share_confirmation_and_dispatch`: exercise palette, footer click, Details action-bar click, tree Action row Enter/click and direct `c`; each first sets `ConfirmKind::Clean` and never starts immediately; after confirmation each starts `clean target:alpha`.
- `ide_direct_shortcut_disabled_error_has_action_prefix`: select target with only build supported; press `t`; assert status `action disabled: adapter does not support verb \`test\`` (update pinned test at old line `15749-15753`).
- Update existing tests that assert raw direct-key reasons (e.g., `task_execution_request_and_disabled_target_verbs`, `execution_context_focus_and_selection_verb_reasons_shared_by_keys_palette_footer`) to expect the unified `action disabled: ` wording where the path is a dispatched action.

Run: `cargo test --locked -p polyorch-cli --bin polyorch ide_ctrl_modified_bare_keys -- --test-threads=1`
Expected: FAIL (compile/test missing/new behavior).

- [ ] **Step 2: Implement the registry and unified dispatch**

Create `tui_action.rs` with the exact structs/functions above; derive `Copy/Clone/Debug/PartialEq/Eq` as needed; keep all 35 action ids and target verb mappings/labels unchanged. In `tui_fullscreen.rs`:
- Remove duplicated definitions and import from `tui_action`.
- Implement `dispatch_action`: check `palette_action_enabled`; on Err set `action disabled: <reason>`; if `target.clean`, resolve parent target with `selection_parent_target` and set `ConfirmKind::Clean { target: Selection::Node(key) }` without executing; otherwise call `execute_action`.
- Implement `execute_action` for all action ids (execution/refresh/filter/files/main/logs/view/outline/help), moving the existing `dispatch_palette_action` body here; route `handle_palette_key`, `handle_palette_mouse`, `activate_footer_action`, `activate_details_action_at`, `dispatch_details_action`, `outline_click` Row::Action, and `confirm_accept` Clean through `dispatch_action`/`execute_action`.
- In `handle_key`, gate all bare single-key shortcuts with `bare_key_allowed` (no CONTROL/ALT); keep explicit Ctrl-C/Ctrl-Z/Ctrl-E/Ctrl-P/Ctrl-R/Ctrl-U only; map direct `b/t/p/r/c`, `x`, `f/w/l/g/G`, `n/N/F2/Delete/e/a`, `w/e`, `z/h`, `?`, `:` through `dispatch_action` or existing explicit paths; ensure `Ctrl-B`/`Ctrl-T`/`Ctrl-L`/`Ctrl-H`/`Ctrl-Q` are ignored.
- In `confirm_accept` Clean, invoke `execute_action("target.clean", flags, now_ms)` after checking current parent equals confirmation target and enablement.
- Update help/docs strings later in Task 8; keep tests compiling.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

```bash
git add crates/polyorch-cli/src/tui_action.rs crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/src/main.rs crates/polyorch-cli/tests/tui_exec.rs
git commit -s -m "feat(tui): unify action dispatch and clean confirmation"
```

---

### Task 2: Tri-state target capability and fail-closed enablement

**Files:**
- Modify: `crates/polyorch-cli/src/tui_action.rs` (`TargetCapability` or in `tui_fullscreen.rs` if it needs `DescribeInfo`)
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (`DescribeInfo`, `target_verb_enabled`, refresh/expand-all hydration, tree/action-bar/palette paths)
- Test: inline `tui_fullscreen.rs` tests

**Interfaces:**
- Consumes Task 1 `dispatch_action`, `target_action_verb`, `target_unsupported_verb_reason`, `TARGET_VERBS`.
- Produces `enum TargetCapability { Known(Vec<String>), Unknown }`; `DescribeInfo::capability(&self) -> TargetCapability` (`Some(verbs)` -> `Known`, `None` -> `Unknown`); `App::hydrate_target_capabilities(&mut self, flags: &Flags)`; `target_verb_enabled` returns `Err("target capability unknown (describe unavailable)")` for target keys when capability is not `Known` (missing cache, stored `Err`, or omitted `verbs`).

- [ ] **Step 1: Write failing tests**

- `ide_capability_unknown_fails_closed_across_surfaces`: construct target with `details` entry `Err(...)` or `Ok(DescribeInfo { verbs: None, .. })`; assert `palette_action_enabled("target.build")` is Err unknown; tree row shows `Build b (disabled)`; action bar button disabled; direct `b` status is `action disabled: target capability unknown (describe unavailable)`; `exec_plan_for_selection("build")` fails.
- `ide_refresh_hydrates_expanded_target_capabilities`: two targets expanded with `Actions` group expanded; refresh clears describe cache; assert both targets' action rows still show correct disabled markers without selecting the unselected one (create one process manifest with build only and one with all verbs).
- `ide_expand_all_hydrates_target_capabilities`: invoke `outline.expand_all` through palette/dispatch; assert all targets have describe cache loaded and unsupported rows disabled.
- `ide_shortcut_unsupported_verb_uses_action_disabled_prefix`: keep/update prefix test from Task 1 for supported-known-unsupported verb and unknown capability.

Run: `cargo test --locked -p polyorch-cli --bin polyorch ide_capability_unknown -- --test-threads=1`
Expected: FAIL.

- [ ] **Step 2: Implement tri-state capability and hydration**

- Change `target_verb_enabled`: for non-target return `Ok(())`; for target require `details.get(key)` = `Some(Ok(info))` with `Some(verbs)` else Err unknown; check membership otherwise.
- `outline_lines` disabled marker, `action_bar_buttons` enabled state, and `palette_action_enabled` already derive from `target_verb_enabled`; verify no direct path bypasses `dispatch_action`.
- Add `hydrate_target_capabilities`: collect target keys from `expanded`/`actions_expanded`/selection; call `ensure_describe` for each. Call after `apply_refresh` and after `outline.expand_all`; ensure `set_selection`/startup still ensure selected target.
- Store describe failure as `Err` as today; `DescribeInfo::capability()` maps absent `verbs` to `Unknown`.
- Keep `describe` response shape unchanged; update only docs in Task 8.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

```bash
git add crates/polyorch-cli/src/tui_action.rs crates/polyorch-cli/src/tui_fullscreen.rs
git commit -s -m "feat(tui): fail closed on unknown target capabilities"
```

---

### Task 3: Fallback Files view, rect overlap, and layout breakpoints

**Files:**
- Modify: `crates/polyorch-cli/src/tui_layout.rs`
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (`pane_title`, `frame_pane`, `handle_key` collapse intercept, tiny Help/Palette fallback)
- Test: `tui_layout.rs` unit tests and inline `tui_fullscreen.rs` tests; PTY test in `tests/tui_exec.rs` for narrow Files access

**Interfaces:**
- Consumes `PaneId`, `PanelState`, `LayoutMode`, `LayoutAreas`, `LayoutAreas::pane/inner_pane`, `normalize_focus`.
- Produces `PaneId::is_visible` returning true for all four panes in fallback; `cycle_visible` order Workspace -> Files -> Main -> Logs; `layout_areas` non-Ide behavior: if `focus == PaneId::Files`, return `LayoutMode::Single` with only `panes[Files]=body` (others zero); otherwise existing Compact/Stacked/Single three-pane rects; disjoint invariant for all visible non-zero panes; `layout_areas` Stacked branch requires `body_h >= 12`.

- [ ] **Step 1: Write failing tests**

- `ide_both_sidebar_collapsed_logs_zoom_has_disjoint_rects`: `PanelState` both sidebar collapsed + `zoomed = Some(Logs)`; assert `pane(Main)` and `pane(Logs)` are not both non-zero overlapping; Logs rect is full body minus rail; clicking Logs at its center focuses Logs and keeps zoom.
- `ide_fallback_files_focus_full_body_and_tab_cycle`: at 80x24 and 60x14, Tab cycles Workspace -> Files -> Main -> Logs; focus Files renders Files full body with title `Files` and no Workspace/Main/Logs rects; Enter on a file selects preview and focuses Main; `Esc` behavior unchanged. Add PTY test `tty_fullscreen_narrow_files_focus_and_edit_entry`.
- `ide_stacked_requires_body_height_twelve`: `60x14` (body 9) is Single; `60x18` (body 13) remains Stacked; update existing layout boundary assertions.
- `ide_fallback_hides_title_buttons_and_ignores_retained_collapse`: collapse Workspace in Ide, resize to Compact; assert no pane title button hits and Enter/Space activates selected row rather than reporting `layout controls require wide layout`.
- `ide_tiny_help_palette_footer_fallback`: at `40x10`/`20x4`/`10x3`, Help and Palette render a fallback line in footer/header when `popup_geometry` is None; keyboard scroll/select/Enter/Esc remain active; palette activation works on selected row without popup rect.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_layout ide_ -- --test-threads=1`
Expected: FAIL.

- [ ] **Step 2: Implement layout and fallback behavior**

- Refactor Ide right/sidebar rect assignment into a small helper that clears both `Main` and `Logs` before assigning zoom/collapsed/normal rects, then apply the same rects for the rail branch; keep rail rect separate.
- Update `PaneId::is_visible`/`cycle_visible`/`normalize_focus` for fallback Files; update `layout_areas` focus-Files full-body branch and Stacked `body_h >= 12`; update `pane_title` fallback Single index to `[n/4]` (Files = 4) and keep Ide titles unchanged.
- In `frame_pane`, only create/register `PaneControl::{Collapse,Zoom}` buttons when `layout.mode == LayoutMode::Ide`; in `handle_key`, apply the collapsed-pane Enter/Space intercept only when `current_layout_mode() == LayoutMode::Ide`.
- Add tiny Help/Palette rendering in `layout.footer_hints.or(header last row)` when popup geometry is absent; route palette selection/activation without a popup rect using the selected filtered row; keyboard behavior unchanged.
- Update docs/tests that assert old fallback breakpoints/Single indices; keep PTY layout helper updated in the same change.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_layout -- --test-threads=1` and `cargo test --locked -p polyorch-cli --bin polyorch ide_fallback -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

```bash
git add crates/polyorch-cli/src/tui_layout.rs crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/tests/tui_exec.rs
git commit -s -m "fix(tui): restore fallback files access and layout geometry"
```

---

### Task 4: Prompt validation visibility and modal button semantics

**Files:**
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (`App`, `modal_prompt`, draw modal/popup, `handle_confirm_key`, `handle_confirm_mouse`, `handle_prompt_key`, `submit_file_prompt`)
- Test: inline `tui_fullscreen.rs` tests; optional PTY test in `tests/tui_exec.rs`

**Interfaces:**
- Consumes `FilePrompt`, `ConfirmKind`, `prompt_input`, `confirm_cancel_hit`, `confirm_ok_hit`.
- Produces `App.prompt_error: Option<String>` and `App.confirm_discard_hit: Option<Rect>`; `modal_prompt` includes `error: <sanitized>` when `prompt_error` is set and prompt is open; Unsaved popup geometry draws/sets three hit rects (`Save`, `Discard`, `Cancel`); `handle_confirm_key` for Unsaved accepts `s`/`Enter` save, `d` discard, `Esc`/Ctrl-C cancel, ignores Y/N; Delete/Clean accept `y/Y/Enter` confirm and `n/N/Esc` cancel without CTRL/ALT; `handle_prompt_key` rejects CTRL/ALT except Ctrl-U clear; global Ctrl-C behavior unchanged.

- [ ] **Step 1: Write failing tests**

- `ide_file_prompt_validation_error_visible_and_clears`: open new file prompt with duplicate/invalid/protected name; press Enter; assert `file_prompt.is_some()`, `prompt_error` contains the error, rendered popup/footer text contains `error:`; type a character or Backspace/Ctrl-U; assert `prompt_error` cleared; Esc closes prompt and clears input/error.
- `ide_unsaved_modal_three_buttons_keyboard_and_mouse`: dirty edit then `q` or selection; assert prompt/buttons show Save/Discard/Cancel; mouse-click each button rect in separate fresh cases exercises save/discard/cancel; keyboard s/Enter save, d discard, Esc cancel; Y/Enter? assert Y is no-op for Unsaved while Delete/Clean still confirm on Enter/Y.
- `ide_confirm_rejects_ctrl_variants_and_ctrl_z`: Confirm modal with Delete, send Ctrl-Y/Ctrl-Enter; assert no delete; Unsaved send Ctrl-S/Ctrl-D; assert no save/discard; Confirm/Prompt send Ctrl-Z; assert `KeyOutcome::Continue` not Suspend and modal remains.

Run: `cargo test --locked -p polyorch-cli --bin polyorch ide_file_prompt_validation_error -- --test-threads=1`
Expected: FAIL.

- [ ] **Step 2: Implement modal changes**

- Add `prompt_error` clearing on prompt open, char, Backspace, Ctrl-U, Esc; set sanitized error on `submit_file_prompt` failure without closing prompt; include it in modal popup rows and footer/header fallback.
- Add `confirm_discard_hit`; in draw modal, for `ConfirmKind::Unsaved` render `[ Save ]  [ Discard ]  [ Cancel ]` (geometry within popup inner width; fall back to text buttons when inner width < 24, mouse only when rects fit). Set all three rects; for Delete/Clean keep existing Cancel/Confirm layout.
- Update `handle_confirm_mouse` for Unsaved: each rect invokes save/discard/cancel; ignore outside clicks. Update `handle_confirm_key` with `!ctrl && !alt` for char keys, `s/Enter`, `d`, `Esc`; keep Ctrl-C global cancel. Update `handle_prompt_key` to ignore CTRL/ALT except Ctrl-U; make global Ctrl-Z not suspend in Confirm/Prompt (only Normal/Help/Palette/Filter or Edit undo).
- Update `footer_token_plan`/modal prompt text for Unsaved to match buttons (`s save`, `d discard`, `Esc cancel`), and existing tests asserting generic Confirm.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

```bash
git add crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/tests/tui_exec.rs
git commit -s -m "fix(tui): show prompt errors and fix unsaved modal controls"
```

---

### Task 5: Stream, force-cancel, exit cleanup, and execution gate

**Files:**
- Modify: `crates/polyorch-cli/src/tui_exec.rs` (`read_bounded_lines`, stream wait loop; test-only idle-wait counter)
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (`RunningJob.rx`/force-cancel, `run()` cleanup, `palette_action_enabled`/`request_execution` disabled gate, debug draw-error hook)
- Test: `crates/polyorch-cli/src/tui_exec.rs` unit tests and `crates/polyorch-cli/tests/tui_exec.rs` PTY tests; `tui_fullscreen.rs` inline tests

**Interfaces:**
- Consumes `RunningJob`, `UiEvent`, `EventWriter`, `service_running`, `CancelAction`, `abort_active_child`, `run_with_mode`, `App.disabled`.
- Produces: `read_bounded_lines` emits each final partial line once; stream worker has a bounded wait when `rx_closed && !child_finished` with test-only `IDLE_WAIT_COUNT` increment; `RunningJob.rx: Option<Receiver<UiEvent>>` (or an equivalent take/drop before join) so `CancelAction::Force` drops the receiver before `handle.join()`; `run()` calls `abort_active_child()` on `Ok(Err)`/panic paths; `palette_action_enabled` returns `Err(reason)` from `App.disabled` for execution actions (`target.*`, `task.run`, `execution.cancel` still allowed only when running if disabled? return disabled reason for execution starts); `request_execution`/`dispatch_action` surface `action disabled: <reason>`.

- [ ] **Step 1: Write failing tests**

- Unit `read_bounded_lines_emits_unterminated_final_line_once` in `tui_exec.rs`: fake reader returning `b"x"` then EOF; collect sent lines; assert exactly one `x`.
- Integration/PTY `tty_fullscreen_stream_unterminated_line_once_and_early_pipe_close_waits`: run child that prints no final newline (`printf x`) and another that closes stdout/stderr then sleeps 100ms; assert one `event: x`/expected log and that idle wait counter/poll path was exercised (test-only counter >0), no duplicate line.
- Unit/PTY `tty_fullscreen_force_cancel_with_full_ui_channel_does_not_deadlock`: saturate `UiEvent` channel/worker writer then force-cancel; assert service returns within bounded time and no hang.
- PTY `tty_fullscreen_draw_error_aborts_running_child_group`: debug hook `POLYORCH_TUI_TEST_DRAW_ERROR_AFTER_START=1` triggers draw error after child start; assert child/group gone and terminal restored.
- Unit `ide_execution_disabled_gate_blocks_dispatch_and_palette`: `App` with `disabled=Some("CI")`; assert palette/direct execution returns `action disabled: CI` and no running job.

Run: `cargo test --locked -p polyorch-cli --bin polyorch read_bounded_lines_emits_unterminated -- --test-threads=1`
Expected: FAIL.

- [ ] **Step 2: Implement stream/cancel/cleanup/gate fixes**

- Track buffered bytes; in `Ok(0)` branch send once and clear `buf`/`truncated` before break, or remove the post-loop duplicate send.
- In the worker loop when `rx_closed && !child_finished`, call `std::thread::sleep(Duration::from_millis(20))` (or bounded child wait) instead of tight `recv_timeout(Disconnected)` loop; increment test-only counter in that sleep path.
- Change `RunningJob.rx` to `Option<Receiver<UiEvent>>` and adapt `service_running`; in `CancelAction::Force` take/drop receiver before `handle.join()`, then abort/clear status; keep eventual child group sweep. Ensure normal drain uses `if let Some(rx)`.
- In `run()` `Ok(Err(error))` cleanup path call `abort_active_child()` before returning 1; add debug draw-error-after-start hook checked in event loop after first running job (mirroring panic hook) for test.
- Check `self.disabled` in `palette_action_enabled` for execution actions and in `request_execution`/`dispatch_action`; `execution.cancel` remains available only when running.
- Update `tests/tui_exec.rs` PTY parser/expectations if output timing changes.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_exec -- --test-threads=1` and `cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

```bash
git add crates/polyorch-cli/src/tui_exec.rs crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/tests/tui_exec.rs
git commit -s -m "fix(tui): harden stream cancel and exit cleanup"
```

---

### Task 6: Edit limits, read-only mode, undo grouping, CRLF preview, cursor, scrollbar

**Files:**
- Modify: `crates/polyorch-cli/src/tui_edit.rs`
- Modify: `crates/polyorch-cli/src/tui_files.rs` (`FilePreview::lines` CRLF display strip)
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (edit key handlers, `save_current_edit`, `edit_render_lines`, `edit_cursor_visual_for`, draw Edit geometry/scrollbar)
- Test: unit tests in `tui_edit.rs`, `tui_files.rs`, inline `tui_fullscreen.rs`

**Interfaces:**
- Consumes `EditSession`, `EDIT_LIMIT_BYTES`, `FilePreview`, `preview_rows_for`, `edit_sanitized_rows`, `edit_cursor_visual_for`, `ensure_edit_cursor_visible`.
- Produces:
  - `pub(crate) fn insert_char(&mut self, ch: char) -> Result<(), &'static str>` and `insert_newline(&mut self) -> Result<(), &'static str>` returning `Err("file exceeds edit limit")` when growth exceeds `EDIT_LIMIT_BYTES`; `insert_tab(&mut self) -> Result<(), &'static str>` inserts two spaces with one snapshot.
  - `UndoEntry { lines: Vec<String>, cursor_row: usize, cursor_col: usize }`; `undo`/`redo` restore cursor; consecutive printable insertions share one undo block until non-insert edit/cursor move/newline/Tab/undo/redo.
  - `open` rejects `stat_strict(rel).mode & 0o222 == 0` with `Err("file is read-only")`.
  - `FileTree::preview` splits on `\n` and strips one trailing `\r` per display line; bytes/truncated/binary/invalid UTF-8 fields unchanged.
  - Edit render/wrap width reserves last column when rows overflow; `edit_render_lines` synthesizes the empty cursor visual row when cursor is past the last wrapped row; clean `save_current_edit` returns status `no changes` without calling `FsRoot::write_file_exact_mode`.

- [ ] **Step 1: Write failing tests**

- `edit_insert_rejects_growth_beyond_limit`: open a file at limit/minus small bytes; assert `insert_char`/`insert_newline` Err at boundary, bytes/lines unchanged for refused edit; assert a new-file draft cannot save above limit.
- `edit_open_refuses_read_only_mode_file`: create 0444 file; assert `EditSession::open` Err "file is read-only"; 0644/0755 remain openable.
- `edit_undo_groups_insertions_restores_cursor_and_tab_is_one_step`: type `abc` via three `insert_char`; move cursor; type `d`; Ctrl-Z restores `abc`/cursor; undo restores initial; Tab then single Ctrl-Z removes both spaces; redo restores cursor/content.
- `file_preview_strips_crlf_display_suffix`: write `a\r\nb\r\n`; assert preview lines `["a","b",""]` (no trailing `\r`); mixed/lone CR behavior unchanged.
- `ide_edit_exact_width_cursor_visible_and_scrollbar_reserved`: file with line length exactly pane inner width minus? assert cursor at end of exact-width line has a rendered cursor row; overflowing edit reserves last column and scrollbar does not overwrite text/cursor cell; wheel still scrolls.
- `clean_save_does_not_rewrite_file`: delete file after opening clean session? Better instrument via read-only? Assert `save_current_edit` returns no-changes and does not change bytes/mtime (use same bytes and status assertion plus simulated external delete: clean save should not recreate/read? Ensure no write by status and file unchanged).

Run: `cargo test --locked -p polyorch-cli --bin polyorch edit_insert_rejects_growth -- --test-threads=1`
Expected: FAIL.

- [ ] **Step 2: Implement edit/preview/render fixes**

- Add `byte_len` tracking or compute serialized length before mutation; reject when `len + added > EDIT_LIMIT_BYTES`; update `handle_edit_key` to show sanitized error and keep state; update all tests/callers for `Result` returns.
- Change undo storage to `UndoEntry`; add grouping flag; ensure `undo`/`redo` restore cursor and dirty behavior expected by tests; make Tab call `insert_tab` once; `insert_newline`/`backspace`/`delete_forward` start new blocks.
- `open`: stat first; after read reject no-write-bit mode; keep mode for save.
- `FileTree::preview`: strip trailing `\r` per line for display.
- In Edit draw/geometry: compute wrap width as `inner.width - 1` when overflow (mirror preview/Details scrollbar reservation) for render, cursor visibility, and total rows; fix `edit_render_lines` for synthesized cursor row; keep mouse wheel path; `save_current_edit` early-return clean non-new session with `set_status_info("no changes")`.
- Update existing edit/fullscreen tests for new `Result` calls and cursor/scrollbar geometry.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_edit -- --test-threads=1` and `cargo test --locked -p polyorch-cli --bin polyorch ide_edit -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

```bash
git add crates/polyorch-cli/src/tui_edit.rs crates/polyorch-cli/src/tui_files.rs crates/polyorch-cli/src/tui_fullscreen.rs
git commit -s -m "fix(tui): harden edit limits undo and preview"
```

---

### Task 7: Files/security boundaries, focus bookkeeping, sanitizer, durability

**Files:**
- Modify: `crates/polyorch-cli/src/tui_files.rs` (protected scan, stat_strict kind, row mutation gate)
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (F2/Delete dispatch gate, outline_click `focus_pane`, Esc filter order)
- Modify: `crates/polyorch-cli/src/tui.rs` (`sanitize_terminal_text` extended escapes)
- Modify: `crates/polyorch-core/src/fs.rs` (`fsync` parent directory after replace/create)
- Test: `tui_files.rs`/`tui.rs`/`fs.rs` unit tests and inline `tui_fullscreen.rs` tests

**Interfaces:**
- Consumes `FileTree`, `FsRoot::stat_strict`, `rename_noreplace`, `remove_dir_all_strict`, `write_file_exact_mode`, `create_file_exclusive`, `sanitize_terminal_text`, `focus_pane`.
- Produces: `const MAX_PROTECTED_SCAN_ENTRIES: usize = 100_000; const MAX_PROTECTED_SCAN_DEPTH: usize = 64;` recursive protected scan returns `Err` on non-UTF-8 entry, scan-limit exhaustion, or depth overflow; `FileTree::rename`/`delete` use `stat_strict` current kind and reject symlink/other kinds; F2/Delete call `dispatch_action("files.rename"/"files.delete")`; `outline_click` uses `focus_pane(PaneId::Workspace)`; Esc clears Files filter first when Files focused and Workspace filter first when Workspace/Main/Logs focused; sanitizer escapes U+00AD, U+180E, U+2060, U+FFF9-FFFB, U+FE00-FE0F, U+E0100-E01EF; core fs calls `fsync` on parent directory after create/replace.

- [ ] **Step 1: Write failing tests**

- `file_tree_protected_scan_fails_closed_on_non_utf8_descendants`: create dir containing non-UTF-8-named subdir containing `.git`; assert delete/rename ancestor Err mentioning non-UTF-8 refusal; protected state remains.
- `file_tree_protected_scan_refuses_over_budget_and_depth`: call private scan helper with small remaining budget/depth and assert Err; production constants are 100_000/64.
- `file_tree_rename_delete_use_stat_strict_and_reject_symlink_other`: symlink/Other/FIFO rows refused by direct `rename`/`delete` APIs and by F2/Delete keys; protected dir F2 refused before opening prompt with same status as palette.
- `ide_outline_click_uses_focus_pane_bookkeeping`: focus Files, click Outline section/action/action-group/reference; assert `last_navigator`/`last_sidebar_focus` updated; Tab to Main, Esc returns to Workspace.
- `ide_esc_clears_focused_filter_first`: set both workspace and files filters; Esc in Files clears files filter only; Esc in Workspace clears workspace filter only.
- `sanitize_escapes_extended_invisible_format_chars`: assert U+00AD/U+180E/U+2060/U+FFF9/U+FE0F/U+E0100 render as `\u{...}` escapes; existing ESC/bidi/C0 assertions remain.
- `write_file_exact_mode_and_create_file_exclusive_fsync_parent_directory`: core fs tests still pass; add test hook/spy if feasible or call both and assert success plus no temp residue (parent fsync error path documented).

Run: `cargo test --locked -p polyorch-cli --bin polyorch file_tree_protected_scan -- --test-threads=1`
Expected: FAIL.

- [ ] **Step 2: Implement files/security fixes**

- Replace recursive scan with helper taking `&mut remaining` and `depth`; first check non-UTF-8 entry -> Err; decrement per entry; reject depth > 64 or remaining exhausted; propagate Err through `ensure_not_protected` so delete/rename refuse with specific message.
- Change `FileTree::rename`/`delete` to `stat_strict(rel)` for current kind; reject symlink/other/non-regular/dir mismatch; keep protected checks for target/ancestors/descendants. Route F2/Delete through `dispatch_action` (Task 1) to share `palette_action_enabled` and `action disabled:` status.
- Replace direct `app.focus = PaneId::Workspace` assignments in `outline_click` with `app.focus_pane(PaneId::Workspace)` (ensure no borrow conflicts; mirror existing behavior for expander/action/action-group/reference). Update global Esc filter ordering by focus.
- Extend sanitizer match ranges; ensure `char_display_width` remains unchanged for allowed characters; keep tabs behavior.
- In `polyorch-core/src/fs.rs`, after `finalize_replace` in `write_file_exact_mode` and after write/fchmod in `create_file_exclusive`, call `libc::fsync(parent.as_raw_fd())` (cfg(unix), map error via `PolyError::io`) before returning; keep temp cleanup on error. Document metadata/xattr/hardlink and concurrent-writer residuals in `DESIGN.md`/Task 8 docs.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_files -- --test-threads=1`, `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`, `cargo test --locked -p polyorch-core --lib fs::tests -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

```bash
git add crates/polyorch-cli/src/tui_files.rs crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/src/tui.rs crates/polyorch-core/src/fs.rs
git commit -s -m "fix(tui): harden filesystem and focus boundaries"
```

---

### Task 8: Wrapper help, Orca guard test/claims, docs, and evidence ledger

**Files:**
- Modify: `polyorch.sh` (TUI `-h` content)
- Modify: `scripts/check-entry.sh` (required TUI help terms)
- Modify: `crates/polyorch-cli/tests/tui_view.rs` (doc marker assertions)
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (injectable Orca env lookup + test; help text terms; status/help strings as needed)
- Modify: `docs/derived/cli.md`, `docs/tutorials.md`, `docs/plans/tui-ide-layout/DESIGN.md`, `docs/plans/tui-ide-layout/PLAN.md`, `docs/governance/tui-ide-layout-evidence.md`, `docs/plans/README.md`
- Test: `tui_fullscreen.rs`, `tui_view.rs`, `scripts/check-entry.sh --self-test` / `check-entry.sh`

**Interfaces:**
- Consumes `orca_file_link_guard_from_env` call site, `help_content`, wrapper help text, `check-entry.sh` marker framework, docs marker tests.
- Produces `fn orca_file_link_guard_from_vars(lookup: impl FnMut(&str) -> bool) -> bool` (or generic fn pointer) used by `orca_file_link_guard_from_env()`; test injects a lookup closure for each of six env names (`ORCA_TERMINAL_HANDLE`, `ORCA_PANE_KEY`, `ORCA_APP_VERSION`, `ORCA_VERSION`, `ORCA_USER_DATA`, `ORCA_WORKSPACE_ID`) without mutating process env; docs use `target:<id>` + verb wording; wrapper help includes D89-D92 terms (`Actions`, Details/Logs action bars, `l`/`g`/`G`, dot directories visible, etc.); evidence negative-proof `#[ignore]` predicate is correct (`! git diff ... | grep -q ...` or explicit added-count check).

- [ ] **Step 1: Write failing marker/tests**

- `scripts/check-entry.sh`: add required terms (e.g., `target Actions`, `Details action`, `Logs action`, `l/g/G`, `dot directories`/`hidden directories`) and run self-test; add matching assertions in `tui_view.rs` doc-marker test (update expected wrapper help contract).
- Add `ide_orca_file_link_guard_detection_uses_injected_env_lookup`: true for each single env marker, false for all-false; guard rendering tests remain enabled/disabled without reading host env.
- Update help/docs test expectations for modal keys (Unsaved s/d/Esc), Clean direct confirmation, capability unknown wording, fallback Files and layout breakpoints.

Run: `bash scripts/check-entry.sh --self-test` and `cargo test --locked -p polyorch-cli --test tui_view -- --test-threads=1`
Expected: FAIL on new markers/wrapper content.

- [ ] **Step 2: Implement docs/help/Orca/evidence sync**

- Update `polyorch.sh` TUI `-h` lines to match D88-D92 and new fallback/modal/action behavior, including target `Actions` group, Details/Logs action bars, Logs `l`/`g`/`G`, default-visible dot directories, fallback Files view, and Unsaved `s`/`d`/`Esc`; update `check-entry.sh` exact required marker list and matching `tui_view.rs` assertions.
- Refactor Orca detection to injectable lookup; rewrite test to not depend on ambient env; update `docs/derived/cli.md`/`docs/tutorials.md` to state `U+2800` is a one-cell blank guard whose layout accounts for it, Preview and Edit titles are guarded, exact six markers; update Orca open-item statement.
- Update `docs/plans/tui-ide-layout/DESIGN.md` header status and mark superseded D86 sections (`Ctrl-B/Ctrl-J`, `max:`, Show-all dotfiles, stale sources) clearly historical or remove stale claims; update `PLAN.md` header (D88 addendum already exists); update `docs/governance/tui-ide-layout-evidence.md` negative proof command and selector prose; update `docs/plans/README.md` with this plan's status row.
- Update TUI help strings (`help_content`) and docs for all changed keys/contracts; document metadata/xattr/hardlink, parent-fsync/crash-durability residual, and deferred SIGQUIT-restore limitation in `docs/derived/cli.md` and `DESIGN.md`; update `docs/derived/cli.md` selector wording to `` `target:<id>` with verb `<verb>` `` and clarify `describe` optional `verbs` target behavior; record D92 query-schema clarification under D93 (do not rewrite D92 history).
- Add `docs/governance/tui-hardening-evidence.md` skeleton updated in Task 10.

Run: `bash scripts/check-entry.sh --self-test`, `bash scripts/check-entry.sh`, `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`, `cargo test --locked -p polyorch-cli --test tui_view -- --test-threads=1`
Expected: PASS.

- [ ] **Step 3: Commit**

```bash
git add polyorch.sh scripts/check-entry.sh crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/tests/tui_view.rs docs/derived/cli.md docs/tutorials.md docs/plans/tui-ide-layout/DESIGN.md docs/plans/tui-ide-layout/PLAN.md docs/governance/tui-ide-layout-evidence.md docs/plans/README.md docs/governance/tui-hardening-evidence.md
git commit -s -m "docs(tui): sync help docs orca claims and evidence"
```

---

### Task 9: Split terminal module and move fullscreen tests

**Files:**
- Create: `crates/polyorch-cli/src/tui_terminal.rs`
- Create: `crates/polyorch-cli/src/tui_fullscreen/tests.rs`
- Modify: `crates/polyorch-cli/src/main.rs` (`mod tui_terminal;`)
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (remove moved terminal items; replace inline test module with `#[cfg(test)] mod tests;`)

**Interfaces:**
- Consumes all current terminal lifecycle items: `TERMINATE_REQUESTED`, `PANIC_ACTIVE/PANIC_RAW/PANIC_ALT/PANIC_MOUSE`, `PANIC_HOOK`, `ORIGINAL_TERMIOS`, `SUSPEND_REQUESTED`, `TERM_*`, `MOUSE_*`, `TerminalOps`, `RealOps`, `TerminalSession`, `emergency_restore`, `install_panic_hook`, signal guard, `perform_suspend`, `SuspendOutcome`, `report_suspend_error` (keep `event_loop`, `poll_event`, `should_redraw`, `run` in `tui_fullscreen.rs` unless an item is purely terminal-session).
- Produces equivalent `pub(crate)` items in `tui_terminal.rs`; fullscreen imports them; tests remain byte-for-byte behavior-equivalent (same test count 123 before later task additions), with terminal-specific tests importing `crate::tui_terminal::*` as needed.

- [ ] **Step 1: Record baseline before move**

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1 > /tmp/tui-before.log 2>&1; grep 'test result:' /tmp/tui-before.log`
Expected: PASS with exact passed count; keep log for comparison.

- [ ] **Step 2: Move terminal code and tests mechanically**

- Create `tui_terminal.rs` with moved terminal/session/signal/suspend code and any module-local tests; make types/functions `pub(crate)` as required; import into `tui_fullscreen.rs` (`use crate::tui_terminal::*;`) and remove duplicates.
- Create `tui_fullscreen/tests.rs` and move the entire existing `mod tests` body; replace inline module with `#[cfg(test)] mod tests;` so `use super::*` still sees fullscreen items and test-only visibility works; add `use crate::tui_terminal::*;` in tests if needed.
- Do not change behavior or assertions; only visibility/imports/paths.

Run: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1 > /tmp/tui-after.log 2>&1; grep 'test result:' /tmp/tui-after.log`
Expected: PASS; passed count equals baseline (plus any tests added in Tasks 1-8, no test skipped/removed).

- [ ] **Step 3: Commit**

```bash
git add crates/polyorch-cli/src/tui_terminal.rs crates/polyorch-cli/src/tui_fullscreen/tests.rs crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/src/main.rs
git commit -s -m "refactor(tui): split terminal module and move tests"
```

---

### Task 10: Final gates, negative proofs, evidence, and handoff

**Files:**
- Create/modify: `docs/governance/tui-hardening-evidence.md`
- Modify: `docs/plans/tui-hardening/DESIGN.md` (status if needed), `docs/plans/tui-hardening/PLAN.md` (checkboxes/verification notes), `docs/plans/README.md` (implemented status)
- Modify: `.agents/memorys/decisions.md` only if a final clarification is needed (append under D93; never rewrite D92 history)

**Interfaces:**
- Consumes all Tasks 1-9; produces recorded evidence and verified workspace state.

- [ ] **Step 1: Run full gate chain**

Run:
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
bash scripts/check.sh --strict
for lane in fast msrv integration security system perf; do bash scripts/ci/run-lane.sh "$lane"; done
cargo build --locked -p polyorch-cli --bin polyorch
stat -c '%y' target/debug/polyorch
```
Expected: all rc=0; `check.sh` `fail=0`; six lanes PASS; binary timestamp newer than source changes; record exact test totals and lane results in `docs/governance/tui-hardening-evidence.md`.

- [ ] **Step 2: Record negative proofs**

For each rule, plant a minimal source mutation, run the exact test command, record rc=101/non-zero failure, restore source, rerun green:
- remove `bare_key_allowed` check in `handle_key` -> `ide_ctrl_modified_bare_keys_do_not_dispatch` red;
- make direct `c` bypass Clean confirmation -> `ide_direct_c_clean_requires_confirmation` red;
- make `target_verb_enabled` return `Ok(())` for Unknown -> `ide_capability_unknown_fails_closed` red;
- restore overlapping rect assignment / old overlap path -> `ide_both_sidebar_collapsed_logs_zoom_has_disjoint_rects` red;
- reintroduce duplicate post-loop send -> `read_bounded_lines_emits_unterminated_final_line_once` red;
- hide prompt error -> `ide_file_prompt_validation_error_visible_and_clears` red;
- disable parent-dir fsync? (if test hook) or non-UTF-8 scan fail-closed -> `file_tree_protected_scan_fails_closed_on_non_utf8_descendants` red.

Record command, red rc, green rc, and restore provenance (committed source) in `docs/governance/tui-hardening-evidence.md`.

- [ ] **Step 3: Sync generated layers and update plan/README**

Run:
```bash
python3 scripts/decisions_archive.py --write-index
python3 scripts/context-budget-check.py --write
python3 scripts/agents/agents-cli.py sync
bash scripts/check.sh --strict
```
Update plan checkboxes and `docs/plans/README.md` row to implemented locally with evidence link; keep no push/public release/remote CI claim.

- [ ] **Step 4: Commit**

```bash
git add docs/governance/tui-hardening-evidence.md docs/plans/tui-hardening/DESIGN.md docs/plans/tui-hardening/PLAN.md docs/plans/README.md .agents/memorys/decisions.md
git commit -s -m "test(tui): add hardening evidence and final verification"
```
