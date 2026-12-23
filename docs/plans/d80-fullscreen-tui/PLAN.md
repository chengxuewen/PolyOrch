# D80 Full-Screen Interactive TUI Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use parallel-subagent-delivery (recommended, for multi-task dispatch) or executing-plans (inline) to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Upgrade `polyorch tui` from the line-oriented snapshot/REPL into a real full-screen interactive terminal UI (panes, keyboard navigation, help, live event log, cancellation, resize, terminal restore), while preserving the line mode as `--plain`/disabled fallback.

**Architecture:** A new `tui_fullscreen` module owns raw terminal setup/restore and the ratatui/crossterm event loop; it renders target list, details, events, header, and status panes from cached query results. Execution stays a thin frontend over the existing CLI engine: a background thread calls `tui_exec::run` with a bounded channel `Write` adapter, and `x`/Ctrl-C forwards SIGINT to the child process group via `tui_exec::cancel_running_child`. Line mode and all existing query/execution/gating contracts remain unchanged.

**Tech Stack:** Rust 2021/MSRV 1.85, `ratatui 0.29` + `crossterm 0.28` (ratatui 0.30 requires Rust 1.88 and is rejected), existing `polyorch-cli`/`polyorch-core`/`polyorch-adapters` APIs, Linux PTY tests using existing `libc::openpty` helper patterns.

**Spec:** `.agents/memorys/decisions.md` D80 (2026-12-23), `docs/derived/cli.md` TUI contract, `docs/tutorials.md` TUI section, and `docs/plans/next-gen-orchestrator/PLAN.md` §2.7/§9/§12.

## Global Constraints

- Work on branch `next`; do not push or publish; new commits use `git commit -s` and C9 shape (`type(scope): lowercase imperative`, <=72 chars, body lines <=72).
- Keep the TUI a thin frontend: reuse `query_data`, `tui_exec::run`/`run_stream`, CLI scheduler, and child-owned secret redaction; no duplicate execution engine, no credential reads, no new scheduler/provider logic.
- Product gate precedence remains `dry-run` -> `CI` -> `TERM unavailable or dumb` -> `non-TTY`; full-screen mode launches only when `disabled_reason(flags)` is `None` and `--plain` is not set. Disabled/non-TTY/`--plain` paths must keep existing line-mode output, exit behavior, and no-workspace-write guarantees.
- Add `--plain` as a product flag in `main.rs`; it selects line mode and must never be forwarded to child processes (`child_args` unchanged).
- Dependency decision: add `ratatui = "0.29"` (default crossterm backend; resolves crossterm 0.28); do not use ratatui 0.30 (MSRV 1.88 > workspace 1.85). Regenerate `Cargo.lock` and `docs/governance/dependency-license-manifest.json`; allow the permissive `LLVM-exception` token in `scripts/ci/dependency_license_manifest.py` because transitive `linux-raw-sys`/`rustix`/`wasi` use `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT`.
- Terminal safety: every path that enters raw mode/alternate screen must restore terminal state on normal exit, panic, and SIGINT/SIGTERM; full-screen output must use sanitized strings from `tui::sanitize_terminal_text`; child event lines remain sanitized/redacted by `tui_exec`.
- Preserve existing line-mode PTY tests by explicitly passing `--plain` for enabled-TTY line-mode tests; keep gating-matrix tests for dry-run/CI/TERM proving disabled TTY falls back to line mode. PTY tests are `#[cfg(target_os = "linux")]` and must set an explicit 100x30 PTY window size with timeout/Drop cleanup.
- No `opencode`-style agent chat, server/client split, mouse UI, markdown/diff editor, Web UI, or IDE/LSP surface in this phase.
- All artifacts are English (C4); Chinese only in chat. Keep `status.md` < 8,000 B and `AGENTS.md` <= 16 KiB; regenerate generated layers via `context-budget-check.py --write`, `decisions_archive.py --write-index`, and `agents-cli.py sync`; never hand-edit generated regions.
- Final verification: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, `bash scripts/check.sh --strict`, and all six lanes (`fast`, `msrv`, `integration`, `security`, `system`, `perf`).

## Review Focus

1. `polyorch tui` must be visibly full-screen on an enabled interactive TTY (alternate screen, bordered target/details/events panes, header and status bars, selection/help highlights) and must restore the terminal cleanly on `q`, Ctrl-C, external SIGTERM, and panic; non-TTY/CI/TERM/dry-run/`--plain` must stay line-oriented with no state writes.
2. Selecting another target with `j`/`k`/arrows must update the Details pane; `Tab` must move focus; `PgUp`/`PgDn`/`Home`/`End` must scroll the bounded event log without panic on empty/short logs; `?` must show and close keybindings help; small/zero-size resize must not underflow or panic.
3. `b`/`t`/`p`/`r`/`c` must run the existing CLI engine in a background thread with a bounded channel so the UI keeps redrawing and stays responsive; live events must appear in Events, target state must show running/ok/failed, `q` during a run must cancel and exit after the child is reaped, and `x`/Ctrl-C must cancel the child process group (including fake-tool/language-adapter cancellation) without orphans.
4. Secret values from child logs must stay redacted in the full-screen Events pane; malformed/non-UTF-8/control-character child output must never corrupt the terminal or panic rendering; child crash/error fallback lines must be displayed unchanged.
5. Dependency/license/MSRV gates, generated docs/INDEX/AGENTS/CONTEXT-BUDGET, and the tracked plan checkboxes must all remain consistent; existing line-mode TUI/query/execution/PTY tests must not regress.

---

### Task 1: Add dependency/license plumbing, `--plain`, and the full-screen shell

**Files:**
- Modify: `Cargo.toml` (workspace dependency `ratatui = "0.29"`)
- Modify: `crates/polyorch-cli/Cargo.toml` (`ratatui = { workspace = true }`)
- Modify: `scripts/ci/dependency_license_manifest.py` (allow `LLVM-exception`)
- Regenerate: `Cargo.lock`, `docs/governance/dependency-license-manifest.json`
- Modify: `crates/polyorch-cli/src/main.rs` (`Flags.plain`, `--plain` parse, usage string, `mod tui_fullscreen;`)
- Modify: `crates/polyorch-cli/src/tui.rs` (`serve` dispatch to `tui_fullscreen::run` when enabled and not plain; keep line loop as fallback)
- Create: `crates/polyorch-cli/src/tui_fullscreen.rs`
- Modify: `crates/polyorch-cli/tests/tui_exec.rs` (winsize in PTY helper, screen-text parser helper, existing enabled-TTY line tests pass `--plain`, add full-screen smoke test)

**Interfaces:**
- Consumes: `Flags`, `query_data`, `tui_exec::disabled_reason`, `tui_exec::run`, `tui::sanitize_terminal_text`, `tui::render_error`.
- Produces:
  - `Flags.plain: bool` (default false); `parse_flags` recognizes `--plain`; `usage()` advertises it.
  - `pub(crate) fn tui_fullscreen::run(flags: &Flags) -> i32` returning 0 on clean quit, 1 on initialization/terminal error.
  - `tui::serve`: after `safe_flags.no_subprocess_probes = true` and `disabled = disabled_reason(flags)`, if `!flags.plain && disabled.is_none()` call `tui_fullscreen::run(flags)`; otherwise run existing line loop unchanged.
  - Minimum full-screen App: load workspace via `query_data("list")` + `query_data("describe", Some("target:<id>"))`; render header (`PolyOrch TUI`, `targets: N  tasks: M  envs: K`, `execution: enabled`), left `Targets (N)` list, right `Details` pane, `Events (N lines)` empty-state pane, bottom status/key footer; `q`/Ctrl-C exits and restores terminal; `?`/help and other keys may be placeholders until Task 2/3.
  - Use `ratatui::try_init()`/`ratatui::restore()` (or equivalent explicit raw-mode + alternate-screen setup with panic/signal restoration) and a unix SIGINT/SIGTERM guard that requests exit while idle; do not duplicate `tui_exec` child signal forwarding.
- PTY test helper changes:
  - Set `libc::TIOCSWINSZ` to 30 rows x 100 cols on the PTY slave before spawn.
  - Add a minimal ANSI screen parser helper (handles CSI cursor moves/clear/SGR ignore, CR/LF, box-drawing/ASCII chars) for screen-text assertions; do not assert raw diff-stream contiguous strings.
  - Change existing enabled-TTY line-mode tests (`tty_success_*`, `tty_failure_*`, `tty_large_*`, `tty_secret_*`, `tty_child_crash_*`, `tty_ctrl_c_*`, `tty_directed_sigterm_*`) to spawn `["--plain", "tui"]`; keep gating-matrix tests (`dry-run`/CI/TERM) without `--plain` to prove disabled fallback.
  - Add `tty_fullscreen_renders_workspace_and_restores`: process-manifest workspace with target `demo` (or two targets), spawn `["tui"]`, wait for screen text containing `PolyOrch TUI`, `execution: enabled`, `Targets (`, `Details`, `Events (`, send `q`, assert exit 0, raw output contains alternate-screen enter `\x1b[?1049h` and leave `\x1b[?1049l`, and no `.polyorch`/lock writes for read-only startup.

- [ ] **Step 1: Write failing tests for dispatch, `--plain`, and full-screen smoke**

Update `tests/tui_exec.rs` helpers/tests above. Also add a unit assertion in `main.rs`/`tui.rs` tests that `Flags::default().plain == false` and that `parse_flags` accepts `--plain` without treating it as a selector. Run:
```bash
cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1
cargo test --locked -p polyorch-cli --bin polyorch
```
Expected: new `--plain`/full-screen test FAILS because flag/module/full-screen shell is missing; existing `--plain` tests fail until the flag exists.

- [ ] **Step 2: Add dependency and license allowlist; verify locked build/license gate**

Add `ratatui = "0.29"` to workspace dependencies and CLI dependency; add `"LLVM-exception"` to `ALLOWED_LICENSES` in `scripts/ci/dependency_license_manifest.py`. Run `cargo check -p polyorch-cli` (without `--locked`) to refresh `Cargo.lock`, then:
```bash
python3 scripts/ci/dependency_license_manifest.py --write
python3 scripts/ci/check-licenses.py --self-test
python3 scripts/ci/check-licenses.py
```
Expected: `check-licenses: ok`; lockfile pins ratatui 0.29/crossterm 0.28 and transitive crates. Do not use ratatui 0.30.

- [ ] **Step 3: Add `--plain`, dispatch, and minimal full-screen shell**

Implement `Flags.plain`/parse/usage, `mod tui_fullscreen;`, `tui::serve` dispatch, terminal setup/restore (including panic and signal restoration), App workspace loading, header/targets/details/events/footer rendering, and `q`/Ctrl-C exit. Keep line path byte-for-byte behavior for fallback. Do not add execution/navigation yet.

- [ ] **Step 4: Run targeted tests and commit**

Run:
```bash
cargo fmt --all -- --check
cargo clippy -p polyorch-cli --all-targets --locked -- -D warnings
cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1
cargo test --locked -p polyorch-cli --test t2b_tui --test tui_view
```
Expected: PASS; line-mode PTY tests use `--plain`, full-screen smoke passes with alt-screen enter/leave.

```bash
git add Cargo.toml Cargo.lock crates/polyorch-cli/Cargo.toml crates/polyorch-cli/src/main.rs crates/polyorch-cli/src/tui.rs crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/tests/tui_exec.rs scripts/ci/dependency_license_manifest.py docs/governance/dependency-license-manifest.json
git commit -s -m "feat(tui): add full-screen shell and plain fallback"
```

---

### Task 2: Add target navigation, focus/scroll, help overlay, and deterministic screen-state tests

**Files:**
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs`
- Modify: `crates/polyorch-cli/tests/tui_exec.rs`

**Interfaces:**
- Consumes: Task 1 App/state/rendering and PTY helpers.
- Produces:
  - `Focus { Targets, Logs }`; `TargetState { Idle, Running, Ok, Failed }`.
  - Key handling: `Up`/`k`, `Down`/`j` move target selection when Targets focused; `Tab`/`BackTab` toggle focus; `PgUp`/`PgDn` and `Home`/`End` scroll Events (`log_scroll` bounded, no panic when empty); `?` toggles help overlay; `Esc` closes help or clears status; `q` quits when idle. `q` during execution is completed in Task 3.
  - Details pane reflects selected target fields (`selector`, `adapter`, `needs`, `platforms`, `platformSet`, absent values `-`); target list highlights selection, shows adapter and state (`running`/`ok`/`failed`), and scrolls/selects safely if empty.
  - Help overlay is centered/clamped to `frame.area()` (no underflow at small/zero sizes), shows `Keybindings` and key descriptions including `b/t/p/r/c`, `x`/Ctrl-C, `?`, `q`, and notes line-mode `--plain`.
- Unit tests in `tui_fullscreen.rs` `#[cfg(test)]` cover pure helpers (target sorting/empty workspace/absent fields, scroll clamp, key-state transitions) without requiring a real TTY.
- PTY integration test `tty_fullscreen_navigates_and_help` (two process targets `alpha`, `beta` with `needs=["target:alpha"]`): wait for initial screen; send `j`; assert screen shows `selector  target:beta` (via screen parser); send `?`; assert `Keybindings`; send `?` to close; send `q`; assert exit 0 and alt-screen leave.

- [ ] **Step 1: Write failing navigation/help tests**

Add pure state tests and PTY test above. Run:
```bash
cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests
cargo test --locked -p polyorch-cli --test tui_exec pty::tty_fullscreen_navigates_and_help -- --nocapture
```
Expected: FAIL on missing key handling/help/selection updates.

- [ ] **Step 2: Implement navigation, focus, scrolling, help overlay**

Implement state keys/rendering above using ratatui `List`/`Paragraph`/`Clear`/`Block`; sanitize all rendered fields; keep layout constraints safe for small areas. Ensure no query writes or native tool launches.

- [ ] **Step 3: Run targeted tests and commit**

Run:
```bash
cargo fmt --all -- --check
cargo clippy -p polyorch-cli --all-targets --locked -- -D warnings
cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests
cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1
```
Expected: PASS.

```bash
git add crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/tests/tui_exec.rs
git commit -s -m "feat(tui): add full-screen navigation and help"
```

---

### Task 3: Wire background execution, live event streaming, cancellation, and target state

**Files:**
- Modify: `crates/polyorch-cli/src/tui_exec.rs`
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs`
- Modify: `crates/polyorch-cli/tests/tui_exec.rs`

**Interfaces:**
- Consumes: `tui_exec::run(flags, &TuiExecRequest, &mut dyn Write) -> i32`, existing `TuiExecRequest`, `render_event_line`, signal handling in `run_stream`, `tui::sanitize_terminal_text`.
- Produces:
  - `pub(crate) fn tui_exec::cancel_running_child() -> bool`: reads active child process group (set by `run_stream`) and sends SIGINT to `-pgid`; returns `true` if a group was signalled. On non-unix returns false. Does not duplicate signal handlers.
  - Full-screen execution: `execute_selected(verb: &'static str)` (verbs `build`, `test`, `pack`, `run`, `clean`) resolves selected `target:<id>`, sets target state `Running`, status `running <verb> target:<id>`, spawns a thread with cloned `Flags` and owned `TuiExecRequest`; thread writes through an `EventWriter: Write` backed by `mpsc::sync_channel(256)` emitting `UiEvent::Line(String)` on newline (plus partial-line flush on Drop) and `UiEvent::Done { verb, selector, code }`.
  - Main UI loop drains channel each tick (50 ms poll) without blocking; appends sanitized lines to bounded `VecDeque` (cap 5000, tail-follow by default, scroll offset clamped); updates target state `Ok` for code 0 else `Failed`, status `<verb> <selector> exited <code>`, clears running/rx.
  - Keys `b/t/p/r/c` start execution only when no job is running (status message otherwise); `x` cancels running child; Ctrl-C cancels running child when active, otherwise quits; `q` when running sets `pending_quit`, requests cancel, and exits when Done arrives; `q` when idle exits immediately. If channel disconnects without Done, clear running state and mark failed, respecting `pending_quit`.
  - `EventWriter` must not duplicate redaction or event parsing; display lines already produced by `tui_exec::run`.
- PTY integration tests:
  - `tty_fullscreen_renders_panes_navigates_executes_and_restores` (process targets `alpha`/`beta`, `beta` needs `alpha`): wait initial, `j` select beta, `b`, wait `beta.txt` and `alpha.txt`, wait screen `build target:beta exited 0`, `q`, exit 0, alt-screen enter/leave, details/events present.
  - `tty_fullscreen_ctrl_c_cancels_running_target` (Python target with fake `uv` on PATH sleeping 30 s; pyproject/uv.lock structure matching existing language fixture): start with `b`, wait `python/sleep.pid`, send raw `\x03` Ctrl-C, wait screen `build target:python exited 1`, assert recorded pid gone, `q`, exit 0, alt-screen restored.
  - Add line-mode tests still proving `--plain` execution/secret/signal behavior.
- Unit tests in `tui_exec.rs` for `cancel_running_child()` false when no group is active; do not send signals in unit tests.

- [ ] **Step 1: Write failing execution/cancel/state tests**

Add sync-channel/EventWriter unit tests where practical (partial line/line splitting; channel completion) and the full-screen PTY tests above. Run:
```bash
cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1
```
Expected: full-screen execution/cancel tests FAIL until wiring exists.

- [ ] **Step 2: Implement cancellation seam and background execution UI**

Add `cancel_running_child` in `tui_exec.rs`; implement `EventWriter`, channel drain, verbs/status/state, cancel/quit semantics, bounded log scroll, and colored event lines in `tui_fullscreen.rs`. Ensure UI never blocks on child writes, no deadlocks on full channel, no orphan child on q/Ctrl-C, and no duplicated redaction/scheduling. Preserve line-mode `tui_exec::run`/`run_stream` behavior.

- [ ] **Step 3: Run targeted + full CLI tests and commit**

Run:
```bash
cargo fmt --all -- --check
cargo clippy -p polyorch-cli --all-targets --locked -- -D warnings
cargo test --locked -p polyorch-cli --bin polyorch
cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1
cargo test --locked -p polyorch-cli
```
Expected: PASS; secrets stay `<redacted:NAME>` in full-screen Events; Ctrl-C/x reaps child; `q` exits 0 after cancel; alt-screen leave observed.

```bash
git add crates/polyorch-cli/src/tui_exec.rs crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/tests/tui_exec.rs
git commit -s -m "feat(tui): stream full-screen execution and cancel"
```

---

### Task 4: Update TUI docs/decisions/status, sync generated layers, and run full verification

**Files:**
- Modify: `docs/derived/cli.md` (full-screen default/`--plain`/fallback/panes/keys/gates/restore; preserve `Client ordering` MCP->TUI->IDE ordering required by `t2c_ide.rs`; no duplicate engine/credentials wording)
- Modify: `docs/tutorials.md` (full-screen layout/keys/transcript, `--plain` fallback, wrapper commands, line-mode contract markers retained)
- Modify: `examples/README.md`, `examples/tutorial/README.md` (full-screen vs `--plain` note)
- Modify: `docs/derived/onboarding.md` (if stale), `docs/derived/outline.md`, `docs/plans/next-gen-orchestrator/PLAN.md` (D80 status, T2B-9 wording)
- Modify: `crates/polyorch-cli/tests/tui_view.rs` (doc-contract markers for full-screen docs: `ratatui`, `alternate screen`, `Keybindings`, `--plain`, `./polyorch.sh tui`, existing markers)
- Modify: `.agents/memorys/status.md` (D80 landed; verification counts/date within 8,000 B)
- Modify: `.agents/memorys/decisions.md` (D80 implementation status update) + regenerate `.agents/memorys/decisions/INDEX.md`
- Regenerate via tools: `AGENTS.md`, `docs/governance/CONTEXT-BUDGET.md`, `docs/governance/dependency-license-manifest.json`, `Cargo.lock`
- Update checkboxes in this plan (`docs/plans/d80-fullscreen-tui/PLAN.md`)

**Interfaces:**
- Consumes: implemented full-screen behavior and test results.
- Produces: contract/tutorial/status text matching actual behavior; generated layers within budget; all gates/lanes green.

- [ ] **Step 1: Add failing doc-contract assertions, then update docs**

Add markers above to `tui_view.rs` doc test; run `cargo test --locked -p polyorch-cli --test tui_view` and verify FAIL before docs update. Update `docs/derived/cli.md`/`docs/tutorials.md` etc to describe:
- TTY + enabled execution default full-screen; non-TTY/CI/TERM/dry-run/`--plain` line fallback;
- panes/header/status/keymap/help/cancel/quit/restore;
- background execution + bounded channel + Ctrl-C/x child-group cancel; child-owned redaction/cleanup; no engine duplication;
- `./polyorch.sh tui` wrapper remains exec/TTY-preserving; `./polyorch.sh tui -h` static help.
Keep `Client ordering` sentence and `execution: enabled`, `execution: disabled (<reason>)`, `targets (`, `Targets (`, `--dry-run`, `stderr:` markers required by existing tests.

- [ ] **Step 2: Synchronize generated layers/status within budgets**

Update `.agents/memorys/status.md` and decision D80 status concisely; run:
```bash
python3 scripts/context-budget-check.py --write
python3 scripts/decisions_archive.py --write-index
python3 scripts/agents/agents-cli.py sync
python3 scripts/agents/agents-cli.py check
python3 scripts/context-budget-check.py
```
Verify `status.md` < 8,000 B and `AGENTS.md` <= 16 KiB; trim source text instead of weakening caps if needed.

- [ ] **Step 3: Run full verification**

Run:
```bash
python3 scripts/check-docs-links.py --self-test && python3 scripts/check-docs-links.py
python3 scripts/ci/check-doc-examples.py --self-test && python3 scripts/ci/check-doc-examples.py
python3 scripts/check-conventions.py
python3 scripts/ci/check-licenses.py --self-test && python3 scripts/ci/check-licenses.py
python3 scripts/context-budget-check.py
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
Expected: all PASS; PTY full-screen tests prove layout/navigation/execution/cancel/restore; line-mode tests remain green; license manifest includes ratatui/crossterm/LLVM-exception; check.sh 38 legs; six lanes PASS.

- [ ] **Step 4: Commit only changed paths**

Inspect `git status --short`; stage only files changed by this plan (include `Cargo.lock`, license manifest, docs, decision/INDEX/status, generated AGENTS/CONTEXT-BUDGET, plan checkboxes, and source/test files if not committed earlier):
```bash
git add Cargo.toml Cargo.lock crates/polyorch-cli/Cargo.toml \
  crates/polyorch-cli/src/main.rs crates/polyorch-cli/src/tui.rs \
  crates/polyorch-cli/src/tui_exec.rs crates/polyorch-cli/src/tui_fullscreen.rs \
  crates/polyorch-cli/tests/tui_exec.rs crates/polyorch-cli/tests/tui_view.rs \
  scripts/ci/dependency_license_manifest.py \
  docs/governance/dependency-license-manifest.json docs/governance/CONTEXT-BUDGET.md \
  docs/derived/cli.md docs/derived/onboarding.md docs/derived/outline.md \
  docs/tutorials.md examples/README.md examples/tutorial/README.md \
  docs/plans/next-gen-orchestrator/PLAN.md docs/plans/d80-fullscreen-tui/PLAN.md \
  .agents/memorys/status.md .agents/memorys/decisions.md \
  .agents/memorys/decisions/INDEX.md AGENTS.md
git commit -s -m "docs(tui): document full-screen interactive frontend"
```
Adjust staging to exclude files already committed in Task 1-3 and never stage unrelated dirty worktree files.
