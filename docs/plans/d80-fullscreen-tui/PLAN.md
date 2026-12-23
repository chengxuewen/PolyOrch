# D80 Full-Screen Interactive TUI Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use parallel-subagent-delivery (recommended, for multi-task dispatch) or executing-plans (inline) to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Upgrade `polyorch tui` from the line-oriented snapshot/REPL into a real full-screen interactive terminal UI (panes, keyboard navigation, help, live event log, cancellation, resize, terminal restore), while preserving the line mode as `--plain`/disabled fallback.

**Architecture:** A new `tui_fullscreen` module owns the terminal session (raw mode, alternate screen, cursor, panic hook, signal guards), bounds, and the ratatui/crossterm event loop. It renders target/details/events/status panes from cached `query_data` results and runs execution in a background worker through existing `tui_exec` seams with a bounded channel. Full-screen mode owns SIGINT/SIGTERM permanently; `tui_exec` provides an external-signal mode that does not replace the UI handler, plus an async-signal-safe group signal helper. Line mode and all existing query/execution/gating contracts remain unchanged.

**Tech Stack:** Rust 2021/MSRV 1.85, `ratatui 0.29` (using its `ratatui::crossterm` re-export; resolves crossterm 0.28.1), pinned transitive `instability 0.3.10`, existing `polyorch-cli`/`polyorch-core`/`polyorch-adapters` APIs, Linux PTY tests using `libc::openpty` + `setsid`/`TIOCSCTTY` + explicit 100x30 winsize.

**Spec:** `.agents/memorys/decisions.md` D80 (2026-12-23), `docs/derived/cli.md` TUI contract, `docs/tutorials.md` TUI section, and `docs/plans/next-gen-orchestrator/PLAN.md` §2.7/§9/§12. External primary metadata (crates.io index checked 2026-12-23): ratatui 0.29.0 `rust-version = 1.74`, ratatui 0.30.2 `rust-version = 1.88`, instability 0.3.10 `rust-version = 1.64`, instability 0.3.14 `rust-version = 1.88`.

## Global Constraints

- Work on branch `next`; do not push or publish; commits use `git commit -s` and C9 shape (`type(scope): lowercase imperative`, <=72 chars, body lines <=72).
- Keep the TUI a thin frontend: reuse `query_data`, `tui_exec::run`/`run_stream`, CLI scheduler, and child-owned secret redaction; no duplicate execution engine, no credential reads, no new scheduler/provider logic.
- Product gate precedence remains `dry-run` -> `CI` -> `TERM unavailable or dumb` -> `non-TTY`; full-screen launches only when `disabled_reason(flags)` is `None` and `--plain` is not set. Disabled/non-TTY/`--plain` paths keep existing line-mode output/exit behavior and no-workspace-write guarantees.
- Add `--plain` as a product flag in `main.rs`; it selects line mode and is never forwarded to child processes (`child_args` unchanged).
- **Dependency policy:** add only `ratatui = { version = "0.29", default-features = false, features = ["crossterm"] }` to the workspace; use `ratatui::crossterm` re-export (do not add a second crossterm dependency/version). Pin `instability` to `0.3.10` in `Cargo.lock` (`cargo update -p instability --precise 0.3.10`) because `instability >= 0.3.11` requires Rust 1.88 and breaks the MSRV 1.85 lane. Regenerate `Cargo.lock` and `docs/governance/dependency-license-manifest.json`; verify `cargo tree -p polyorch-cli -i crossterm` shows one crossterm 0.28.1. Do not use ratatui 0.30.
- **License gate:** make `scripts/ci/dependency_license_manifest.py::license_ok` SPDX-`WITH`-aware: allow `LLVM-exception` only immediately after `WITH` on `Apache-2.0` (reject standalone `LLVM-exception`, `MIT WITH LLVM-exception`, unknown exceptions); add positive/negative self-test cases and invoke them from `python3 scripts/ci/check-licenses.py --self-test`.
- **Signal ownership (single owner):** full-screen mode installs one process SIGINT/SIGTERM handler for its lifetime; the handler is async-signal-safe (atomics + `libc::kill` only, no allocation/locks/terminal I/O) and does two things: set `TERMINATE_REQUESTED` and call `tui_exec::signal_active_child(sig)` to forward to the active child group. `tui_exec` adds a `StreamSignalMode::{Managed, External}` seam: line mode keeps existing managed forwarding, full-screen uses `External` so `run_stream` never installs/restores its own signal handlers. External SIGINT/SIGTERM while idle exits restore+1; while a child runs it requests cancel, reaps within the bounded escalation, restores the terminal, and exits 1. Do not call terminal restore from a signal handler.
- **Terminal lifecycle:** do not rely solely on `ratatui::try_init()` (it leaves raw mode on a partial init error and its panic hook restores from any thread). Implement an idempotent `TerminalSession` RAII guard using explicit `enable_raw_mode`/`EnterAlternateScreen`/cursor hide, cleanup on every partial-init error and every `Result`/early return, explicit `LeaveAlternateScreen`/cursor show/disable raw mode on restore, a thread-aware panic hook (restore terminal only when the panicking thread is the UI thread; chain the previous hook), and worker-body `catch_unwind` converting worker panic into `Done { code: 1 }` without restoring the terminal. Add a debug-only (`cfg!(debug_assertions)`) `POLYORCH_TUI_TEST_PANIC=1` failpoint after first draw for restore testing; release builds ignore it.
- **Cancellation policy:** full-screen keeps a pending-cancel latch checked every tick while running (fixes early `x`/Ctrl-C/`q` before `CHILD_PGID` is published); retries `signal_active_child(SIGINT)` until delivered; escalation timeline `0s SIGINT -> 1s SIGTERM -> 2s SIGKILL -> 5s force restore+exit 1`, implemented in a pure `CancelState` tested with a synthetic clock/signal sink. `q` during a run sets `pending_quit`, cancels, and exits 0 only after `Done`; if force deadline is reached exit 1 after restore. On `run_stream` write failure/disconnect, kill the whole `-pgid` (`SIGTERM` then `SIGKILL`) and keep join/wait bounded.
- **Channel/log bounds:** execution writes through `EventWriter` on `mpsc::sync_channel(256)` using blocking sends for backpressure; UI continues draining even during pending quit/terminate, drains at most 256 lines per UI tick, and then processes input/redraw. Retain logs in a `VecDeque` bounded by **5000 lines or 8 MiB of bytes (whichever is smaller)**; lines are already sanitized by `tui_exec`. Worker always drops/flushes `EventWriter` before sending `UiEvent::Done`; receiver drop must not leave the worker blocked. No unbounded log accumulation.
- **Workspace load failures:** run `query_data("list")` before entering full-screen/raw mode; on failure print sanitized `render_error("list", &err)` to stderr, leave terminal untouched, and return 1. Per-target `describe` failure shows adapter `?` and adds a sanitized error line to Events while keeping the UI usable. Empty workspace opens `Targets (0)` with a hint and can quit 0.
- **Sanitization:** reuse/extend `tui::sanitize_terminal_text` to escape bidi/format controls in addition to C0/C1/ESC/CR (`U+061C`, `U+200B..U+200F`, `U+202A..U+202E`, `U+2066..U+2069`, `U+FEFF` as `\u{XXXX}`); every pane and error uses it; tests cover ANSI/OSC/C1/bidi/non-UTF-8/malformed logs.
- **Scope:** first version lists/executes **targets only** (`target:<id>` via `b/t/p/r/c`); `task:<id>` selectors stay in CLI/line mode. No `opencode`-style agent chat, server/client split, mouse UI, markdown/diff editor, Web UI, or IDE/LSP surface in this phase. Linux x64 is the tested platform; non-unix `signal_active_child`/`cancel_running_child` return false and Windows compilation is not claimed.
- **Docs/budgets:** `status.md` is currently 7977/8000 B and `AGENTS.md` 16369/16384 B; Task 4 must compress existing status/plan text before adding D80 completion lines, keep `status.md` < 8,000 B and `AGENTS.md` <= 16 KiB, and regenerate via `context-budget-check.py --write`, `decisions_archive.py --write-index`, and `agents-cli.py sync`. Never hand-edit generated regions.
- All artifacts are English (C4); Chinese only in chat. Final verification: fmt, clippy, workspace tests, `bash scripts/check.sh --strict`, and all six lanes (`fast`, `msrv`, `integration`, `security`, `system`, `perf`).

## Review Focus

1. **Signal/terminal lifecycle:** full-screen is visibly alternate-screen/raw; `q`/Ctrl-C idle exits 0; external SIGINT/SIGTERM idle and during a run cancel/reap/restore/exit 1; panic restore works (debug failpoint); init/list/query/draw failures restore and report sanitized errors; init failure does not leave raw mode.
2. **Cancellation robustness:** `x`/Ctrl-C/`q` immediately after `b` (before child pgid publication) still cancels; a SIGINT-ignoring tool or grandchild is escalated/killed within bounds; `q` during a run exits after reaping; no orphan process group; worker/channel disconnect cannot deadlock the UI.
3. **Full-screen safety/data:** secret canaries from configured secrets stay `<redacted:NAME>` in Events; ANSI/OSC/C1/bidi/non-UTF-8/malformed/child-crash fallback lines render safely; log retention respects line+byte caps; continuous output cannot starve input/redraw.
4. **Layout/input edge cases:** target navigation/selection/detail update, focus toggle, bounded scroll on empty/short/long logs, help overlay close, 40x10/1x1/0x0 layout helpers and PTY resize (SIGWINCH) do not underflow/panic; empty workspace/missing manifest behave as specified.
5. **Repo gates/docs:** ratatui 0.29 resolves one crossterm 0.28.1, instability 0.3.10 passes MSRV 1.85, SPDX `WITH` license tests pass, manifest/lock regenerated; existing line-mode/query/PTY tests remain green (explicit `--plain`, no alt-screen sequence); wrapper static help, READMEs, outline/modules/PLAN/status/AGENTS/INDEX/CONTEXT-BUDGET stay consistent within caps.

---

### Task 1: Dependency/MSRV/license plumbing, `--plain`, terminal-session shell, and PTY infrastructure

**Files:**
- Modify: `Cargo.toml` (ratatui 0.29 workspace dep with minimal features)
- Modify: `crates/polyorch-cli/Cargo.toml` (ratatui workspace dep)
- Modify: `scripts/ci/dependency_license_manifest.py` (SPDX-aware `license_ok` + self-test entrypoint)
- Modify: `scripts/ci/check-licenses.py` (call license self-test in `--self-test`)
- Regenerate: `Cargo.lock`, `docs/governance/dependency-license-manifest.json`
- Modify: `crates/polyorch-cli/src/main.rs` (`Flags.plain`, `--plain`, usage, `mod tui_fullscreen;`)
- Modify: `crates/polyorch-cli/src/tui.rs` (`serve` dispatch; extend sanitizer controls; unit tests)
- Create: `crates/polyorch-cli/src/tui_fullscreen.rs` (`TerminalSession`, preflight load, minimal shell, idle signal guard, debug panic failpoint)
- Modify: `crates/polyorch-cli/tests/tui_exec.rs` (PTY winsize + controlling TTY + screen parser unit tests + updates)

**Interfaces:**
- Consumes: `Flags`, `query_data`, `tui_exec::disabled_reason`, `tui::sanitize_terminal_text`, `tui::render_error`.
- Produces:
  - `Flags.plain: bool`; `parse_flags` accepts `--plain`; `usage()` includes it.
  - `pub(crate) fn tui_fullscreen::run(flags: &Flags) -> i32`.
  - `tui::serve`: after safe flags and `disabled = disabled_reason(flags)`, if `!flags.plain && disabled.is_none()` call `tui_fullscreen::run(flags)`; otherwise existing line loop unchanged.
  - `TerminalSession::enter() -> io::Result<Self>` and idempotent `restore()`/`Drop`; explicit raw/alt-screen/cursor setup with cleanup on partial-init error; UI-thread-only panic hook chaining previous hook; `TerminalSession::restore_on_panic()`.
  - Full-screen preflight: `query_data("list")` before `TerminalSession::enter()`; error prints sanitized `error list: ...` to stderr and returns 1; per-target describe errors render adapter `?` and append sanitized error line to Events; empty workspace renders `Targets (0)` hint and quits 0.
  - Minimal shell renders header (`PolyOrch TUI`, `targets: N  tasks: M  envs: K`, `execution: enabled`), `Targets (N)` list with selection `▸`, `Details`, `Events (N lines)` empty state, footer; `q`/Ctrl-C idle exits 0; idle external SIGINT/SIGTERM handler sets atomic, event loop polls 50 ms, restores terminal, exits 1.
  - Debug failpoint: after first draw, if `cfg!(debug_assertions)` and `POLYORCH_TUI_TEST_PANIC=1`, panic on UI thread to exercise panic hook restore.
  - Sanitizer escapes `U+061C`, `U+200B..U+200F`, `U+202A..U+202E`, `U+2066..U+2069`, `U+FEFF` plus existing C0/C1/ESC/CR rules; tabs preserved; tests for exact escapes.
- PTY infrastructure:
  - `libc::TIOCSWINSZ` 30x100 on slave; child pre_exec calls `setsid()` and `ioctl(0, TIOCSCTTY, 0)` so crossterm `/dev/tty` is the PTY; retain timeout/Drop cleanup and extend/refresh reader deadline for long tests.
  - Screen parser helper (CSI `H/f/A/B/C/D/G/d/J/K/X` + private `?25l/h`, `?1049h/l` ignored appropriately, OSC skip, CR/LF, UTF-8/box chars) with unit tests for private-mode and diff-redraw sequences; exported pure helpers in `tui_fullscreen` for details/status formatting so tests assert tokens/helpers, not brittle raw spacing.
  - Existing enabled-TTY line tests spawn `["--plain", "tui"]` and assert no alt-screen sequence; gating-matrix tests stay without `--plain` and assert disabled line output.
  - Add tests: `tty_fullscreen_renders_workspace_and_restores` (process target demo; alt enter/leave; exit 0); `tty_fullscreen_missing_manifest_fails_before_terminal` (no alt-screen sequences, stderr error, exit 1); `tty_fullscreen_empty_workspace_usable` (`Targets (0)`, q exit 0); `tty_fullscreen_panic_restores_terminal` (debug failpoint; nonzero exit + alt leave + termios restored); `tty_line_fallback_never_enters_alt_screen`.

- [ ] **Step 1: Write failing tests for dependency/license policy, `--plain`, preflight, shell, and PTY helpers**

Add `license_ok` self-test expectations (positive/negative SPDX), `Flags.plain`/`--plain` tests, PTY winsize/setsid/screen-parser unit tests, and the Task 1 PTY tests above. Expect the new tests to FAIL (missing flag/module/shell/license API; new symbol compile failure is the accepted red for new types).

- [ ] **Step 2: Add dependency, pin MSRV-safe lock, update license gate/manifest**

Add `ratatui` with `default-features = false, features = ["crossterm"]`; run `cargo check -p polyorch-cli` then `cargo update -p instability --precise 0.3.10`; verify lock shows ratatui 0.29/crossterm 0.28.1/instability 0.3.10. Implement SPDX-aware `license_ok` + self-test; regenerate manifest. Run:
```bash
cargo tree -p polyorch-cli -i crossterm
python3 scripts/ci/dependency_license_manifest.py --self-test
python3 scripts/ci/dependency_license_manifest.py --write
python3 scripts/ci/check-licenses.py --self-test
python3 scripts/ci/check-licenses.py
bash scripts/ci/run-lane.sh msrv
```
Expected: one crossterm 0.28.1; license self-tests/both license scripts PASS; MSRV 1.85 lane PASS with locked graph.

- [ ] **Step 3: Implement `--plain`, preflight, `TerminalSession`, minimal full-screen shell, sanitizer extension**

Implement dispatch, manual terminal session/RAII restore/thread-aware panic hook/idle signal guard, workspace preflight/error behavior, minimal panes/footer, debug panic failpoint, sanitizer extension. Keep line fallback unchanged.

- [ ] **Step 4: Run targeted tests and commit**

Run:
```bash
cargo fmt --all -- --check
cargo clippy -p polyorch-cli --all-targets --locked -- -D warnings
cargo test --locked -p polyorch-cli --bin polyorch
cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1
cargo test --locked -p polyorch-cli --test t2b_tui --test tui_view
```
Expected: PASS. Commit:
```bash
git add Cargo.toml Cargo.lock crates/polyorch-cli/Cargo.toml \
  crates/polyorch-cli/src/main.rs crates/polyorch-cli/src/tui.rs \
  crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/tests/tui_exec.rs \
  scripts/ci/dependency_license_manifest.py scripts/ci/check-licenses.py \
  docs/governance/dependency-license-manifest.json
git commit -s -m "feat(tui): add full-screen session shell and plain flag"
```

---

### Task 2: Navigation, focus/scroll, help overlay, resize, and deterministic render tests

**Files:**
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs`
- Modify: `crates/polyorch-cli/tests/tui_exec.rs`
- Modify: `crates/polyorch-cli/src/tui.rs` (sanitizer tests only if not completed in Task 1)

**Interfaces:**
- Consumes: Task 1 `TerminalSession`, App/preflight, PTY screen parser.
- Produces:
  - `Focus { Targets, Logs }`, `TargetState { Idle, Running, Ok, Failed }`.
  - Key handling: `Up`/`k`, `Down`/`j` target selection in Targets focus; `Tab`/`BackTab` focus toggle; `PgUp`/`PgDn`/`Home`/`End` bounded log scroll; `?` toggle help; `Esc` closes help/clears status; `q` exits when idle. Click/mouse not supported.
  - Pure helpers `detail_lines(&TargetInfo) -> Vec<String>` (labels `selector`, `adapter`, `needs`, `platforms`, `platformSet`; absent `-`), `visible_logs(...)`, `draw_layout(area)`/safe layout rectangles; rendering clamps help popup to `min(width-4,78) x min(height-2,20)` without underflow at 0/tiny sizes.
  - Help overlay contains `Keybindings`, all keys (`↑↓/j k`, `Tab`, `PgUp/PgDn`, `b/t/p/r/c`, `x`/Ctrl-C, `?`/Esc, `q`), contract notes (existing engine/NDJSON, child redaction/cleanup, `--plain`/non-TTY/CI/TERM/dry-run line mode).
- Tests:
  - Unit tests in `tui_fullscreen.rs`: empty targets, absent fields (`-`), scroll clamp (empty/short/long), focus/key transitions, `draw_layout`/`detail_lines` with `TestBackend` 40x10, 1x1, and `Rect::new(0,0,0,0)` no panic/underflow.
  - PTY `tty_fullscreen_navigates_help_and_resizes`: two process targets alpha/beta (`needs=["target:alpha"]`); screen parser waits initial; `j` updates `Details` to beta (assert helper format); `?` shows `Keybindings`; `?` closes; resize `TIOCSWINSZ` to 60x18 then back 100x30 + `SIGWINCH`/poll redraw, assert layout still contains panes; `q` exits 0 + alt leave.
  - PTY `tty_fullscreen_empty_workspace_shows_hint` and sanitizer control/bidi output rendering covered in unit tests.

- [ ] **Step 1: Write failing navigation/help/layout/resize tests**

Add unit and PTY tests above. Expected red: compile failure for new state symbols, then assertion failures before implementation.

- [ ] **Step 2: Implement navigation/focus/scroll/help/resize-safe rendering**

Use ratatui `List`/`Paragraph`/`Clear`/`Block`; sanitize all rendered strings; ensure exact details lines are generated by `detail_lines` and tested directly. No execution wiring yet.

- [ ] **Step 3: Run targeted tests and commit**

Run:
```bash
cargo fmt --all -- --check
cargo clippy -p polyorch-cli --all-targets --locked -- -D warnings
cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests
cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1
```
Expected: PASS. Commit:
```bash
git add crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/tests/tui_exec.rs
git commit -s -m "feat(tui): add full-screen navigation and help"
```

---

### Task 3: Background execution, bounded event channel, signal ownership/escalation, and full-screen safety tests

**Files:**
- Modify: `crates/polyorch-cli/src/tui_exec.rs` (signal mode seam, async-safe group signal helper, write-failure group kill)
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs` (worker/EventWriter/CancelState/status/state/tests)
- Modify: `crates/polyorch-cli/tests/tui_exec.rs` (full-screen execution/cancel/secret/signal/panic/termios tests)

**Interfaces:**
- Consumes: existing `tui_exec::run`/`run_stream`, `TuiExecRequest`, `render_event_line`, `tui::sanitize_terminal_text`.
- Produces:
  - `pub(crate) enum StreamSignalMode { Managed, External }`.
  - `pub(crate) fn tui_exec::run_with_mode(flags: &Flags, request: &TuiExecRequest, output: &mut dyn Write, mode: StreamSignalMode) -> i32` (existing `run` delegates `Managed`); `run_stream_with_mode(program,args,verb,output,mode) -> i32` installs `SignalGuard` only for `Managed`; `External` still publishes/clears `CHILD_PGID` via RAII `ChildPidGuard` and never overwrites process handlers.
  - `pub(crate) fn tui_exec::signal_active_child(signal: i32) -> bool`: atomics + `libc::kill(-pgid, signal)` only (async-signal-safe; non-unix false); `cancel_running_child()` calls it with SIGINT.
  - `run_stream` write-failure/disconnect: kill whole `-pgid` (SIGTERM then bounded SIGKILL), keep reader join/wait bounded for normal descendants; no direct-child-only kill.
  - Full-screen worker: `execute_selected(verb)` spawns a thread with cloned `Flags` + owned request; `EventWriter` wraps `mpsc::sync_channel(256)` blocking sends, emits newline lines and partial-line on Drop; thread `catch_unwind` around `run_with_mode(..., External)`, drops/flushes writer, then sends `UiEvent::Done { verb, selector, code }` (panic -> code 1); UI drains ≤256 lines/tick and continues draining during pending quit; logs `VecDeque` capped at 5000 lines/8 MiB; `TargetState` transitions Idle->Running->Ok/Failed; status `<verb> <selector> exited <code>`.
  - `CancelState` (pure, synthetic-clock unit tests) + UI integration: `pending_cancel` latch retried until signal delivered; escalation 0s SIGINT -> 1s SIGTERM -> 2s SIGKILL -> 5s forced restore+exit 1; `x` cancel without quit; Ctrl-C running cancel else quit; `q` running sets pending_quit+cancel and exits 0 after Done; worker Done clears running/rx and exits pending_quit; channel disconnect clears running/failed.
  - Full-screen owns SIGINT/SIGTERM handler (TerminalSignalGuard) calling `TERMINATE_REQUESTED` + `signal_active_child(sig)`; external idle exits restore+1; external active sets pending_quit/cancel, forwards signal, reaps, restores, exits 1.
- Tests:
  - Unit tests in `tui_fullscreen.rs`: EventWriter line/partial-line/drop flush ordering; channel backpressure with bounded receiver; CancelState transitions/pending/escalation; log retention line+byte caps; no global `CHILD_PGID` false assertion in parallel unit tests.
  - Full-screen PTY process-workspace success/navigation/execute (`alpha`/`beta`, `beta` needs `alpha`): `b` writes both markers, Events/status update, `q` exit 0, alt enter/leave, termios baseline restored (probe termios/mode).
  - Full-screen Python/fake-`uv` cancellation tests: fake script at `ws/fakebin/uv` writes absolute `ws/python/sleep.pid`, optionally spawns grandchild pid file and `exec sleep 30`; tests: raw Ctrl-C cancellation; `x` cancellation; `q` during active run cancels/reaps/exits 0; early cancel sent immediately after `b` still cancels via pending latch; SIGINT-ignoring fake tool (`trap '' INT`) still killed via engine/escalation; assert pids/grandchild gone.
  - Full-screen process-target safety: manifest `secrets = ["SECRET_VAL"]` command echoes env; Events contains `<redacted:SECRET_VAL>`, no plaintext, exit 0; command prints ANSI/OSC/C1/CR/control bytes and malformed container; Events sanitized/no raw ESC; command `kill -9 $PPID` child-crash fallback line shown, TUI remains usable; no orphans.
  - Full-screen external signal tests: idle SIGINT/SIGTERM -> exit 1 + alt leave + termios restored; active SIGTERM with fake uv -> child pid gone, exit 1, alt leave.
  - Full-screen panic restore test via debug failpoint (Task 1) asserts nonzero, alt leave, termios restored; channel write-failure/grandchild unit seam test verifies group kill/bounded join.
  - Keep existing line-mode `--plain` execution/secret/signal tests green.

- [ ] **Step 1: Write failing execution/signal/cancel/safety tests**

Add unit + PTY tests above; expect compile failure for new signal-mode/cancel API, then assertion failures.

- [ ] **Step 2: Implement `tui_exec` seams and full-screen execution**

Implement `StreamSignalMode`/`run_with_mode`/`signal_active_child`/write-failure group kill; full-screen EventWriter/worker/drain/bounds/CancelState/escalation/signal ownership/status; preserve line `run` behavior.

- [ ] **Step 3: Run targeted + full CLI tests and commit**

Run:
```bash
cargo fmt --all -- --check
cargo clippy -p polyorch-cli --all-targets --locked -- -D warnings
cargo test --locked -p polyorch-cli --bin polyorch
cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1
cargo test --locked -p polyorch-cli
```
Expected: PASS; full-screen safety/secret/cancel/restore tests pass; line mode unchanged.

```bash
git add crates/polyorch-cli/src/tui_exec.rs crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/tests/tui_exec.rs
git commit -s -m "feat(tui): stream and cancel full-screen execution"
```

---

### Task 4: Docs/contract/wrapper/README sync, generated layers, and full verification

**Files:**
- Modify: `docs/derived/cli.md`, `docs/tutorials.md`, `docs/derived/outline.md`, `docs/derived/onboarding.md` (only if actual change needed), `docs/plans/next-gen-orchestrator/PLAN.md`, `docs/modules/05-surface-inventory.md`, `docs/README.md`, `README.md`, `README_zh.md`
- Modify: `polyorch.sh` (`tui_usage` static help: full-screen default, `--plain`/disabled fallback, new exit note; keep `-h` static/no binary)
- Modify: `scripts/check-entry.sh` (assert `tui -h` output mentions full-screen/`--plain` and still passes static help/no binary)
- Modify: `crates/polyorch-cli/tests/tui_view.rs` (doc-contract markers: `ratatui`, `alternate screen`, `Keybindings`, `--plain`, `./polyorch.sh tui`, existing markers; preserve `Client ordering` ordering)
- Modify: `.agents/memorys/status.md`, `.agents/memorys/decisions.md` (D80 landed) + regenerate `decisions/INDEX.md`
- Regenerate: `AGENTS.md`, `docs/governance/CONTEXT-BUDGET.md`, `docs/governance/dependency-license-manifest.json` if needed
- Update: `docs/plans/d80-fullscreen-tui/PLAN.md` checkboxes

**Interfaces:**
- Consumes: implemented full-screen behavior/tests.
- Produces: accurate product/help/tutorial/outline/modules/plan/status docs; budgets green; all gates/lanes green.

- [ ] **Step 1: Add failing doc/help contract assertions, then update docs**

Add markers above and `check-entry` static help assertions; run doc tests and expect FAIL before docs update. Update docs to state: TTY+enabled default full-screen; non-TTY/CI/TERM/dry-run/`--plain` line fallback; panes/header/status/keymap/help/resize/cancel/quit/restore; single signal owner/background bounded channel/child-owned secret redaction/cleanup; targets-only first version; no engine duplication; preserve `execution: enabled`, `execution: disabled (<reason>)`, `targets (`, `Targets (`, `--dry-run`, `stderr:`, `Client ordering` MCP->TUI->IDE markers. Update `polyorch.sh tui_usage`, root README/README_zh, docs README, outline non-goals/roadmap, modules inventory, next-gen PLAN D80/T2B-9. Do not list/change `docs/derived/onboarding.md` unless it actually contains stale TUI behavior.

- [ ] **Step 2: Synchronize generated layers/status within budgets**

Edit D80 decision status (landed, verification), update status.md and trim existing condensed sentences first so final `status.md` < 8,000 B and `AGENTS.md` <= 16 KiB. Run:
```bash
python3 scripts/context-budget-check.py --write
python3 scripts/decisions_archive.py --write-index
python3 scripts/agents/agents-cli.py sync
python3 scripts/agents/agents-cli.py check
python3 scripts/context-budget-check.py
```
Expected: PASS; no cap weakened.

- [ ] **Step 3: Run full verification**

Run:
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
Expected: all PASS; MSRV 1.85 locked graph PASS; full-screen PTY tests prove layout/navigation/exec/resize/cancel/signal/panic/termios/secret/safety; line mode `--plain` green; license manifest includes ratatui/crossterm/LLVM-exception; check.sh 38 legs.

- [ ] **Step 4: Commit only changed paths**

Inspect `git status --short`; stage only files changed by this plan (exclude files already committed in Task 1-3 and unrelated dirty files; include plan checkboxes):
```bash
git add docs/derived/cli.md docs/tutorials.md docs/derived/outline.md \
  docs/derived/onboarding.md docs/plans/next-gen-orchestrator/PLAN.md \
  docs/modules/05-surface-inventory.md docs/README.md README.md README_zh.md \
  polyorch.sh scripts/check-entry.sh crates/polyorch-cli/tests/tui_view.rs \
  docs/plans/d80-fullscreen-tui/PLAN.md .agents/memorys/status.md \
  .agents/memorys/decisions.md .agents/memorys/decisions/INDEX.md \
  AGENTS.md docs/governance/CONTEXT-BUDGET.md \
  docs/governance/dependency-license-manifest.json Cargo.lock
# omit any path not actually changed; commit:
git commit -s -m "docs(tui): document full-screen interactive frontend"
```
