# D78 Executable TUI Implementation Plan

> **Historical record / superseded interaction model:** all steps below are implemented for
> the D78 line-oriented executable TUI. [`D80`](../d80-fullscreen-tui/PLAN.md) supersedes
> the "full-screen deferred" interaction decision and makes full-screen the default while
> keeping this line mode as `--plain`/disabled fallback. Keep this file as history and
> implement new TUI work from the D80 plan (see [`../README.md`](../README.md)).

> **For agentic workers:** REQUIRED SUB-SKILL: Use parallel-subagent-delivery (recommended, for multi-task dispatch) or executing-plans (inline) to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Upgrade `polyorch tui` into a thin executable frontend with a line-oriented CMake-like target view (target counts, dependency tree, target details) and safe execution of `build/test/pack/run/clean` through the existing CLI execution path.

**Architecture:** Read-only views are rendered from existing `list`, `graph`, `describe`, and `plan` query contracts: `list` provides target/task/env counts, `graph` provides target `needs` edges for a tree, and `describe`/`plan` provide adapter/detail/plan lines. Execution spawns the current `polyorch` binary with the same selector and forwarded mode flags plus `--json`, drains stdout/stderr concurrently through bounded line readers, renders canonical NDJSON events as they arrive, and never duplicates scheduler, adapter, or credential logic. A line-oriented snapshot is the first-phase shape; full-screen interactive CMake-style TUI is deferred to a later plan/ruling.

**Tech Stack:** Rust `polyorch-cli`, existing NDJSON event schema and query envelopes, `std::process::Command`, `std::io::IsTerminal`, `std::thread::scope`, `std::sync::mpsc::sync_channel`, Linux PTY (`libc::openpty`) test helper guarded `#[cfg(target_os = "linux")]`.

**Spec:** `docs/plans/next-gen-orchestrator/PLAN.md` §2.7 (D78 and the 2026-12-22 target-view addendum) and `docs/derived/cli.md` TUI machine-contract section.

## Global Constraints

- Work on branch `next`; do not push or publish; new commits use `git commit -s` and C9 shape (`type(scope): lowercase imperative`, <=72 chars, body lines <=72).
- Reuse the existing CLI execution engine/scheduler; no duplicate execution engine, no credential ownership, no new third-party terminal UI dependency in this phase.
- Target view uses existing query contracts only: `list` counts/names, `graph` nodes/edges/needs, `describe` details (`adapter`, `needs`, `platforms`, `platformSet`), `plan` steps; no new CLI JSON command or schema change.
- Preserve the existing engine exit-code contract: a failed task produces `taskFinished.exitCode=1` and `runFinished.exitCode=1` (task native exit detail stays in diagnostic detail), `runFinished.exitCode` remains the documented 0..3 process status, and TUI `quit` exits 0 even after a failed child execution.
- Execution gating is mandatory: `--dry-run`, non-TTY stdin/stdout, CI environments, and `TERM` unset/empty/`dumb` disable execution with stable truthful error reasons and zero task execution/workspace writes. Gate precedence: `dry-run` -> `CI` -> `TERM unavailable or dumb` -> `non-TTY`.
- Child invocation is always the current executable (`std::env::current_exe()`) with argv vector + `--json`; child stdin is null; selectors must be non-empty, contain no whitespace/extra token or control characters, and must not start with `-`; forward the selected mode and flags without duplication or dropping: `--locked`/`--frozen`, `--manifest`, `--platform`, `--source`, `--jobs`, `--keep-going`.
- Output is streamed line-by-line with concurrent stdout/stderr readers, bounded channel buffering, and a maximum raw line length (`64 KiB` per line, truncated with an explicit `<truncated>` marker and bounded drain); never accumulate all logs in memory. All values written to the terminal (target names, adapters, needs, statuses, event fields, diagnostic messages, runDir/provenance paths, child stderr, raw fallback) pass through one terminal sanitizer that escapes `\r`, ESC, C0/0x7f, C1 controls, and bidi override code points; `\n` splitting happens before per-line sanitization. Never panic on malformed/non-UTF-8/truncated child output.
- Parent signal handling is explicit: while a child runs, the parent installs temporary SIGINT/SIGTERM handlers that mark cancellation and forward the signal to the child process group (not a blind `SIG_IGN`), the child resets SIGINT/SIGTERM to default and sets Linux parent-death cleanup in `pre_exec`, the parent waits/reaps, restores previous handlers, and renders the child result or a stable fallback failure; no orphaned child or closed-pipe panic. Support is Linux x64 for this phase; PTY/signal tests are guarded `#[cfg(target_os = "linux")]`.
- All repository artifacts are English (C4); Chinese only in chat.
- Docs/status edits preserve context budgets: `status.md` < 8,000 B, `AGENTS.md` <= 16 KiB; run `python3 scripts/context-budget-check.py --write` after editing and trim existing source text if needed (never weaken gates). Coordinate with `docs/plans/d78-examples-selfhost/PLAN.md` Task 4 before editing shared `docs/tutorials.md`/`docs/README.md`/status/PLAN files; preserve the `Client ordering` MCP -> TUI -> IDE sentence required by `crates/polyorch-cli/tests/t2c_ide.rs` and amend the stale "Clients never own subprocesses/credentials" wording explicitly.
- Verify with `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, `bash scripts/check.sh --strict`, and all six local lanes (`fast`, `msrv`, `integration`, `security`, `system`, `perf`) in the final task.

## Review Focus

1. Target counts/tree/details must be correct for branching multi-target `needs` graphs (`target:<id>` and `target:<id>#<verb>`), multiple roots, empty lists, duplicate/unknown/non-target needs, malformed graph values, and query errors; test each fallback without panic.
2. `--dry-run`, non-TTY, CI, and `TERM=dumb`/unset must disable execution with the right reason text and precedence, no marker output, no `polyorch.lock`, and no `.polyorch` writes; every integration test pins its environment explicitly.
3. Child stderr must be drained concurrently with stdout; large stderr, huge newline-less lines, many task logs, and chunk-boundary logs must not deadlock or grow memory without bound; control characters in every rendered field must not corrupt/inject terminal output.
4. Child crash/signal/spawn failure/wait failure or nonzero exit without `runFinished` must produce a stable fallback error and bounded cleanup; Ctrl-C and directed SIGTERM during execution must cancel/reap the child while the TUI remains usable; secret values must stay redacted through TUI rendering.
5. Event rendering must handle optional `exitCode`, missing `runDir`/`provenancePath`/`counts`, nested diagnostic/artifact fields, all success/skip/failure/cancel/timeout statuses, wrong-typed fields, and unknown/malformed lines without panic; tests actually execute the named unit/integration/PTY targets, and docs/status/budget/lane checks match the rendered contract.

---

### Task 1: Add target counts, dependency tree, details, and terminal sanitizer to read-only views

**Files:**
- Modify: `crates/polyorch-cli/src/tui.rs`
- Modify: `crates/polyorch-cli/tests/t2b_tui.rs` (list/dashboard wording assertions only)
- Create: `crates/polyorch-cli/tests/tui_view.rs`

**Interfaces:**
- Consumes: existing `query_data("list" | "graph" | "describe" | "plan")` contracts (`crates/polyorch-cli/src/main.rs:384-431`).
- Produces:
  - `pub(crate) fn sanitize_terminal_text(text: &str) -> String`: splits/keeps caller line boundaries; escapes `\r` as `\\r`, ESC as `\\x1b`, other C0/0x7f as `\\xNN` (tab preserved), C1 U+0080..U+009F and bidi overrides U+202A..U+202E/U+2066..U+2069 as `\\u{XXXX}`; used by ALL terminal-rendered strings (query values, errors, later event fields/stderr/fallback).
  - `render_query("list", data)` returns one line each: `targets (N): ids`, `tasks (M): ids`, `envs (K): ids` (sorted IDs comma+space; empty list renders `-`), values sanitized.
  - `pub(crate) fn render_target_tree(targets: &Value, graph: &Value, adapters: &BTreeMap<String, String>) -> String`:
    - header `Targets (N)`;
    - targets sorted lexicographically; roots are targets with no resolvable `target:` needs; tree placement resolves `target:<id>`/`target:<id>#<verb>` to target id `<id>`; all raw needs are shown sorted/deduplicated in `needs=<comma list or ->` (including task/artifact/unknown refs); unknown refs do not create nodes; cycle/partial/malformed graph data falls back to a flat sorted list; every line is ` <prefix><id> [<adapter or ?>] needs=<...>` with `├─`/`└─`/`│  ` prefixes; never panics on missing fields/wrong types.
  - `render_query("describe", data)` preserves existing selector/kind/id/adapter and adds `needs=<...> platforms=<...> platformSet=<...>` (absent optional fields render `-`), sanitized.
  - `render_dashboard(flags)` includes `targets: N  tasks: M  envs: K` and the `Targets (N)` tree (adapters collected via `query_data("describe", Some("target:<id>"), flags)`, query failure -> `?`); query errors render an error line and never panic. The `execution: enabled|disabled (<reason>)` status line is added in Task 2 when the gate exists.
- Unit tests in `tui.rs` cover: empty lists `-`, branching tree `a <- b`, `a <- c`, multiple roots, sorting, `target:x#build`, non-target need, duplicate/unknown needs, cycle/malformed graph fallback, exact `├─`/`└─`/`│  ` prefixes, describe absent fields, sanitizer escaping (`\r`, ESC, C0, C1, bidi, tab preserved), query-error fallback.
- Integration test `tui_view.rs` copies `tests/fixtures/workspace-min` to temp (no native tool invocation) and runs piped TUI with env `CI` removed and `TERM=xterm`: `schema`, `list`, `describe target:host`, `quit`; assert exit 0, `targets: 2  tasks: 4  envs: 1`, `Targets (2)`, `cpp_core [cmake] needs=-`, `host [cargo] needs=target:cpp_core`, `targets (2): cpp_core, host`, describe `needs=target:cpp_core`, no marker output, no `.polyorch`/`polyorch.lock`.

- [x] **Step 1: Write failing view tests**

Add unit tests in `tui.rs` and `tui_view.rs` above; update `t2b_tui.rs` list/dashboard assertions to the new rendered text and env isolation (`env_remove("CI")`, `env("TERM", "xterm")`).

Run:
```bash
cargo test --locked -p polyorch-cli --bin polyorch
cargo test --locked -p polyorch-cli --test tui_view
cargo test --locked -p polyorch-cli --test t2b_tui
```
Expected: unit/view tests FAIL on missing counts/tree/describe fields/sanitizer; `t2b_tui` proves list wording changed.

- [x] **Step 2: Implement the read-only target view and sanitizer**

Implement `sanitize_terminal_text`, counts, tree, details, dashboard summary/tree. Route all query/error strings through the sanitizer. Do not invoke native tools from read-only views.

- [x] **Step 3: Run targeted tests and commit**

Run the same three commands; expected PASS (workspace tests remain green before commit).

```bash
git add crates/polyorch-cli/src/tui.rs crates/polyorch-cli/tests/t2b_tui.rs crates/polyorch-cli/tests/tui_view.rs
git commit -s -m "feat(tui): add target counts tree and details"
```

---

### Task 2: Add execution command parsing, safety gating, streaming line classification, and help contract

**Files:**
- Create: `crates/polyorch-cli/src/tui_exec.rs`
- Create: `crates/polyorch-cli/tests/tui_exec.rs`
- Modify: `crates/polyorch-cli/src/main.rs` (register `mod tui_exec;`)
- Modify: `crates/polyorch-cli/src/tui.rs` (line classification, dashboard/help, gate integration)
- Modify: `crates/polyorch-cli/tests/t2b_tui.rs` (build gating wording, env isolation)

**Interfaces:**
- Consumes: existing `Flags`, selector grammar, TUI line parser.
- Produces:
  - `#[derive(Debug, PartialEq, Eq)] pub(crate) struct TuiExecRequest { pub verb: &'static str, pub selector: String }`
  - `pub(crate) fn is_exec_verb(cmd: &str) -> bool` for `build`, `test`, `pack`, `run`, `clean`;
  - `pub(crate) fn parse_exec_request(cmd: &str, selector: Option<&str>) -> Result<TuiExecRequest, String>`:
    - missing/empty selector -> `Err("selector is required")`;
    - selector starting with `-` or containing control characters -> `Err("invalid selector")`;
    - selector containing whitespace/extra token -> `Err("unexpected argument")`;
    - error strings are exact and unit-tested.
  - `pub(crate) fn disabled_reason_for(dry_run: bool, ci: bool, stdin_tty: bool, stdout_tty: bool, term: Option<&str>) -> Option<&'static str>` with exact reasons in order: `dry-run`, `CI` (non-empty `CI` env), `TERM unavailable or dumb` (None/empty/`dumb`), `non-TTY` (stdin or stdout not a terminal);
  - `pub(crate) fn disabled_reason(flags: &Flags) -> Option<&'static str>` reads `Flags.dry_run`, non-empty `CI`, `stdin().is_terminal()`, `stdout().is_terminal()`, and `TERM`; unit tests use only the pure function for environment-independent expectations;
  - `pub(crate) fn disabled_error(verb: &str, reason: &str) -> String` -> `error <verb>: execution disabled (<reason>)`;
  - `pub(crate) enum TuiAction { None, Quit, Print(String), Exec(TuiExecRequest) }` and `pub(crate) fn classify_line(line: &str, flags: &Flags, disabled: Option<&str>) -> TuiAction`; `serve` computes `disabled_reason(flags)` once, prints `TuiAction::Print`, and streams `TuiAction::Exec` directly (no accumulation).
- Exact dashboard/help contract:
  - dashboard always prints `execution: enabled` (when `disabled_reason` is None) or `execution: disabled (<reason>)`;
  - help prints read-only commands, `build|test|pack|clean <target-selector>`, `run <target-or-task-selector>`, and the same execution status line;
  - existing `help`/dashboard/query tests updated for exact strings.
- Unit tests: parser exact errors + leading dash/control char/whitespace; `is_exec_verb` true/false matrix; gate precedence combinations (`dry_run+CI`, `CI+TERM-unset`, `TERM-unset+non-TTY`, `dry_run+non-TTY`, each individual reason), exact disabled errors, help/dashboard status lines.
- Integration `tui_exec.rs` valid temp workspace (exact TOML):
```toml
[workspace]
name = "tui-test"
schema = 1
polyorch = ">=0.1,<0.2"

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[tasks.hello]
kind = "exec"
command = ["/bin/sh", "-c", "printf hi > hello.txt"]
outputs = ["hello.txt"]
env_binding = "dev"
exec_binding = "host"
```
  Spawn with piped stdin/stdout and explicit env `env_remove("CI")`, `env("TERM", "xterm")`; send `run task:hello\nquit\n`; assert exit 0, `error run: execution disabled (non-TTY)`, no `hello.txt`, no `polyorch.lock`, no `.polyorch`. Add a second piped command `schema` after the disabled result to prove the TUI stays usable.
  Update `t2b_tui.rs`: same explicit env; assert `build target:python` gives `error build: execution disabled (non-TTY)` (fixture already has target `python`; do not use nonexistent task). Run `--test t2b_tui` in this task.

- [x] **Step 1: Write failing parser/gate tests**

Create a minimal failing `src/tui_exec.rs` skeleton first if needed so unit tests live in `#[cfg(test)] mod tests` (binary crate; integration tests cannot import `pub(crate)` helpers), add unit tests above, and add the piped integration test + `t2b_tui` update. Run `cargo test --locked -p polyorch-cli --bin polyorch`, `--test tui_exec`, `--test t2b_tui`; expected FAIL on missing parser/gate/classifier behavior.

- [x] **Step 2: Implement parser, gate, classifier, and help/dashboard**

Create `tui_exec.rs`, register the module, change `serve` to use `classify_line`/`TuiAction`, and make `--dry-run` take precedence so `polyorch tui --dry-run` never spawns a child. Keep read-only query behavior unchanged; sanitize all rendered help/error/dashboard strings with `sanitize_terminal_text`.

- [x] **Step 3: Run targeted tests and commit**

Run:
```bash
cargo test --locked -p polyorch-cli --bin polyorch
cargo test --locked -p polyorch-cli --test tui_exec
cargo test --locked -p polyorch-cli --test t2b_tui
```
Expected: PASS; no state writes in non-TTY/dry-run tests.

```bash
git add crates/polyorch-cli/src/tui_exec.rs crates/polyorch-cli/src/main.rs crates/polyorch-cli/src/tui.rs crates/polyorch-cli/tests/tui_exec.rs crates/polyorch-cli/tests/t2b_tui.rs
git commit -s -m "feat(tui): gate executable commands"
```

---

### Task 3: Implement streaming child execution, bounded readers, NDJSON rendering, signal handling, and PTY tests

**Files:**
- Modify: `crates/polyorch-cli/src/tui_exec.rs`
- Modify: `crates/polyorch-cli/src/tui.rs`
- Modify: `crates/polyorch-cli/tests/t2b_tui.rs` (only if new exact help/dashboard assertions need adjustment)
- Modify: `crates/polyorch-cli/tests/tui_exec.rs`

**Interfaces:**
- Consumes: `TuiExecRequest`, `Flags`, current CLI binary, `schemas/events.schema.json`, `sanitize_terminal_text`.
- Produces:
  - `pub(crate) fn child_args(request: &TuiExecRequest, flags: &Flags) -> Result<Vec<String>, String>`: `[verb, selector, "--json"]` plus exactly the selected forwarding flags (`--locked` or `--frozen`, `--manifest <path>`, `--platform <id>`, `--source <path>`, `--jobs <n>`, `--keep-going`); returns `Err("--locked and --frozen are mutually exclusive")` if both set, and `Err("dry-run execution is disabled")` if `flags.dry_run`; never forwards `--dry-run`.
  - `pub(crate) fn render_event_line(line: &str) -> Vec<String>` using canonical event fields and `sanitize_terminal_text` on every rendered value:
    - `runStarted` -> `run start command=<command> mode=<mode> platform=<platform> runId=<runId>`;
    - `taskStarted` -> `task <taskId> start kind=<kind> ref=<ref>` plus optional ` verb=<verb>`;
    - `taskLog` -> `log <taskId> <stream>: <sanitized text>`; split embedded `\n`/`\r\n` logical lines and prefix each; preserve empty text; handle chunk boundaries without assuming full lines in one event;
    - `taskDiagnostic` -> `diagnostic <taskId> <diagnostic.code>: <diagnostic.message>` (nested path; missing/non-string fields `-`);
    - `taskArtifact` -> `artifact <taskId> <artifact.id>` (missing/non-string `-`);
    - `taskFinished` -> `task <taskId> <status> exit=<exitCode or -> duration=<durationMs or ->`; statuses `success|failed|skipped|cancelled|timed_out`;
    - `runFinished` -> `run <status> exitCode=<exitCode or -> tasks=<counts.tasks or -> runDir=<runDir or -> provenance=<provenancePath or ->` plus one `diagnostic <code>: <message>` per diagnostic (missing `runDir`/`provenancePath`/`counts` render `-`; statuses `success|success_with_skips|failed|skipped|validation_failed|cancelled|timed_out`);
    - unknown/malformed/wrong-typed/non-object line -> `event: <sanitized raw line>`; never panic.
  - Internal testable streaming seam:
    - `fn run_stream(program: &Path, args: &[String], verb: &str, output: &mut dyn Write) -> i32` (or equivalent private helper) used by `run` with `current_exe()`; it spawns with stdin null, piped stdout/stderr, two scoped reader threads that decode bytes lossily and enforce a `64 KiB` max raw line (truncate with `<truncated>` marker and discard remainder to newline), send `StreamLine { stream, text }` over `sync_channel(256)`, while the main loop drains the channel until both readers finish (never calls `wait()` before draining), writes stdout events via `render_event_line` and stderr as `stderr: <sanitized line>` immediately; then waits/reaps.
    - `run_stream` sets child `pre_exec` (Linux) to reset SIGINT/SIGTERM to default and set `PR_SET_PDEATHSIG(SIGTERM)`; parent installs temporary SIGINT/SIGTERM handlers that set a cancellation atomic and forward the signal to the child PID/process group, waits/reaps, and restores previous handlers; if wait fails writes `error <verb>: wait failed`, if spawn fails writes `error <verb>: cannot start polyorch child` (or stable equivalent tested), if no `runFinished` was rendered: nonzero code -> `error <verb>: child exited with status <code> without runFinished`; signal -> `error <verb>: child exited with signal <signal> without runFinished`; exit 0 -> `error <verb>: child ended without runFinished`; returns child code (1 for signal/wait/spawn failure). `run` uses `current_exe()` and returns the same code, while `serve` continues its loop and still exits 0 on `quit`.
    - `run(flags, request, output)` refuses defensively when `flags.dry_run` with `error <verb>: execution disabled (dry-run)` and returns 1 without spawning.
- PTY test helper requirements:
  - Linux-only guard `#[cfg(target_os = "linux")]`; uses `libc::openpty` + `Command` with slave stdio fds (no `fork`), closes parent slave copies after spawn and sets CLOEXEC; starts a master-reader thread immediately that continuously drains output until EOF or watchdog deadline; `Drop` guard kills the TUI process group, waits/reaps, and closes fds; every wait/read has an explicit timeout.
  - TUI test process is spawned with `CommandExt::process_group(0)` so it leads its own process group; tests send Ctrl-C as `libc::kill(-tui_pid, SIGINT)` after observing `task ... start`/marker synchronization; never signal the cargo test process group.
  - Test workspace uses the Task 2 valid TOML plus `[tasks.fail]` (`command = ["/bin/sh", "-c", "echo bad >&2; exit 7"]`, `outputs = ["fail.txt"]`, bindings), `[tasks.noisy]` (writes >128 KiB stderr and creates output), `[tasks.sleepy]` (`sleep 5` then writes marker), and `[tasks.secret]` (`secrets = ["SECRET_VAL"]`, prints the env value, creates output).

- [x] **Step 1: Write failing unit and PTY tests**

Add unit tests in `tui_exec.rs`:
- `child_args` forwards each flag independently; returns errors for locked+frozen and dry-run; never forwards `--dry-run`;
- `render_event_line` covers every event above, missing/wrong-typed fields (`runDir`, `provenancePath`, `counts`, `durationMs`, `exitCode`, nested diagnostic/artifact), pre-run `runFinished` shape, all statuses, unknown event type, non-object/malformed JSON, empty/multiline `taskLog`, chunk-boundary logs, sanitizer escaping in every field (C0/CR/ESC/C1/bidi/tab), raw fallback sanitization, no panic;
- `sanitize_terminal_text` exact escapes;
- `run_stream` seam tests with executable temp scripts: spawn failure nonexistent path; script that writes >64 KiB to stderr and >pipe-buffer before exiting; script exiting 7 with no `runFinished`; script killed by signal/no `runFinished`; script emitting malformed/truncated NDJSON; script writing a huge newline-less line (assert truncation marker and bounded completion); script exiting 0 without `runFinished`; verify fallback lines and bounded memory/timeout; test `run(flags.dry_run)` refuses.

Add PTY integration tests:
1. **success:** send `run task:hello\nquit\n`; assert exit 0, `execution: enabled`, `run start command=run`, `task hello success exit=0 duration=`, `task hello start`, `run success exitCode=0 tasks=1`, `runDir=`, `provenance=`, and `hello.txt` contains `hi`.
2. **failure stays alive:** send `run task:fail\nlist\nquit\n`; assert `task fail failed exit=1`, `run failed exitCode=1`, diagnostic line, subsequent `list` output, TUI exit 0 on `quit` (diagnostic detail may contain native exit 7; do not assert 7 as event exit code).
3. **large stderr/task log streaming:** send `run task:noisy\nquit\n`; assert completion within test timeout (no deadlock), child reaped, output includes rendered log lines and `stderr:` prefix path only when actual child stderr occurs; assert buffering behavior with unit seam above (task stderr goes through child stdout `taskLog`; direct stderr path is proven by `run_stream` unit test).
4. **gating matrix under TTY:** `polyorch --dry-run tui` with `run task:hello` -> `error run: execution disabled (dry-run)`, no `hello.txt`/`.polyorch`/`polyorch.lock`; `CI=1` with TTY -> `(CI)`; `TERM=dumb` with TTY -> `(TERM unavailable or dumb)`; after a disabled command, send `schema`/`quit` and assert TUI remains usable.
5. **signal cleanup:** start `run task:sleepy`, synchronize on `task sleepy start`, send `kill(-tui_pid, SIGINT)`; assert rendered `task sleepy cancelled exit=1` and `run cancelled exitCode=1` (matching existing CLI cancel contract), sleepy marker absent, TUI still accepts `list` and exits 0 on `quit`, no orphan process remains; add directed SIGTERM-to-TUI test with the same exact assertions; add `run_stream` SIGKILL/no-runFinished fallback test.
6. **secret redaction:** run `task:secret` with `SECRET_VAL=topsecret123`; assert TUI output contains `<redacted:SECRET_VAL>` and never contains `topsecret123`; assert raw stderr/fallback sanitized and no secret env echoed; document redaction owned by child engine, TUI does not read credentials or add parallel redaction.

Update `t2b_tui.rs` only where exact help/dashboard strings changed; keep explicit env isolation and no-writes assertions. Run:
```bash
cargo test --locked -p polyorch-cli --bin polyorch
cargo test --locked -p polyorch-cli --test tui_exec
cargo test --locked -p polyorch-cli --test t2b_tui
```
Expected: FAIL until runner/rendering/signal/PTY implementation is complete.

- [x] **Step 2: Implement streaming execution and rendering**

Implement `child_args`, `render_event_line`, sanitizer use, `run_stream`, `run`, and `serve` streaming support. Ensure reader threads are drained before wait; handle broken pipe/write errors by terminating/waiting child rather than hanging; keep TUI loop alive after child failure/cancellation. No new dependencies.

- [x] **Step 3: Run targeted and full CLI tests and commit**

Run:
```bash
cargo test --locked -p polyorch-cli --bin polyorch
cargo test --locked -p polyorch-cli --test tui_exec
cargo test --locked -p polyorch-cli --test t2b_tui
cargo test --locked -p polyorch-cli
```
Expected: PASS; PTY tests prove success, failure, big output, gating, signal cleanup, secret redaction; unit seam proves stderr/fallback/bounded line handling; piped tests prove no state writes.

```bash
git add crates/polyorch-cli/src/tui_exec.rs crates/polyorch-cli/src/tui.rs crates/polyorch-cli/tests/tui_exec.rs crates/polyorch-cli/tests/t2b_tui.rs
git commit -s -m "feat(tui): stream execution events safely"
```

---

### Task 4: Update TUI contract/tutorial docs, synchronize status, and run full verification

**Files:**
- Modify: `docs/derived/cli.md` (TUI contract; preserve `Client ordering` MCP -> TUI -> IDE wording/order required by `t2c_ide.rs`; amend "Clients never own subprocesses/credentials")
- Modify: `docs/tutorials.md` (TUI target-view/exec tutorial; coordinate with examples plan Task 4)
- Modify: `docs/derived/outline.md` (stale read-only TUI wording)
- Modify: `docs/README.md` (doc/tutorial description if stale)
- Modify: `crates/polyorch-cli/tests/tui_view.rs` (doc-contract assertions for implemented contract markers)
- Modify: `.agents/memorys/status.md` (D78 TUI progress/completion note within budget)
- Modify: `docs/plans/next-gen-orchestrator/PLAN.md` (D78 §9 / §2.7 / T2B-9 client wording status)
- Regenerated only when their sources change: `AGENTS.md`, `docs/governance/CONTEXT-BUDGET.md`, `.agents/memorys/decisions/INDEX.md`.

**Interfaces:**
- Consumes: Task 1-3 behavior and existing docs gates.
- Produces: contract/tutorial text matching actual rendered output and status consistent with implemented scope.

- [x] **Step 1: Add failing doc-contract assertions, then update docs**

Add small assertions in `crates/polyorch-cli/tests/tui_view.rs` (or a dedicated test section) reading `docs/derived/cli.md` and `docs/tutorials.md` that must find the implemented contract markers: `execution: enabled`, `execution: disabled (<reason>)`, `targets (`, `Targets (`, `--dry-run`, `stderr:`, `Client ordering`, and the TUI tutorial command `polyorch tui`. Run `cargo test --locked -p polyorch-cli --test tui_view` first and verify the new doc-contract test FAILS before updating docs, then re-run after docs update for PASS.

Update `docs/derived/cli.md`:
- replace the read-only TUI paragraph with: read-only query commands plus `targets (N)`/tree/describe details; exact execution command syntax/help; gate reasons/precedence (`dry-run`, `CI`, `TERM unavailable or dumb`, `non-TTY`); streaming NDJSON event/stderr rendering, sanitization, bounded line cap, child signal/cancel/reaping and fallback behavior; no duplicate engine/credentials; line-oriented snapshot limitation and deferred full-screen TUI;
- **preserve** `Client ordering` and MCP -> TUI -> IDE ordering sentence required by `t2c_ide.rs`; explicitly rewrite `Clients never own subprocesses/credentials` to distinguish MCP/IDE (no subprocess/credential ownership) from the TUI thin frontend launching the current `polyorch` executable through the existing CLI engine without reading credentials.

Update `docs/tutorials.md` with a concrete TUI section and transcript matching the rendered contract/counts/tree; update stale status wording only to verified current scope. Update `outline.md`/`README.md` stale wording; update `PLAN.md` D78/§9/T2B-9 wording as appropriate without claiming unpassed gates.

- [x] **Step 2: Synchronize generated layers/status within budgets**

Edit `.agents/memorys/status.md` concisely; if over 8,000 B trim older resolved text (never weaken checks). Run:
```bash
python3 scripts/context-budget-check.py --write
python3 scripts/decisions_archive.py --write-index
python3 scripts/agents/agents-cli.py sync
python3 scripts/agents/agents-cli.py check
python3 scripts/context-budget-check.py
```
Verify `status.md` < 8,000 B and `AGENTS.md` <= 16 KiB; if generated AGENTS exceeds 16 KiB, trim source text and re-sync (never hand-edit generated regions).

- [x] **Step 3: Run full verification**

Run:
```bash
python3 scripts/ci/check-doc-examples.py --self-test && python3 scripts/ci/check-doc-examples.py
python3 scripts/check-docs-links.py --self-test && python3 scripts/check-docs-links.py
python3 scripts/check-conventions.py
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
Expected: all PASS; doc-contract test PASS; no gate weakened; docs/status/AGENTS budgets pass; TUI docs match tested behavior.

- [x] **Step 4: Commit only changed paths**

Inspect `git status --short` and stage only files changed by this task (do not blanket-stage unrelated dirty worktree/planning files; commit D78 planning bookkeeping separately if needed, and include the checkbox updates in `docs/plans/d78-executable-tui/PLAN.md` explicitly):
```bash
git add crates/polyorch-cli/tests/tui_view.rs docs/derived/cli.md docs/tutorials.md \
  docs/derived/outline.md docs/README.md .agents/memorys/status.md \
  docs/plans/next-gen-orchestrator/PLAN.md docs/plans/d78-executable-tui/PLAN.md \
  AGENTS.md docs/governance/CONTEXT-BUDGET.md
# Add .agents/memorys/decisions/INDEX.md only if decisions changed and the regenerated file differs.
git commit -s -m "docs(tui): document executable thin frontend"
```
