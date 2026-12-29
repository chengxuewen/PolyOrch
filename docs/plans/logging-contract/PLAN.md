# Logging Presentation and All-Example Log Contract Plan

> Note: `examples/cpp-deps` was later renamed to `examples/dependencies/`; commands below preserve the original path.

> **For agentic workers:** REQUIRED SUB-SKILL: Use `executing-plans` (inline) or
> `parallel-subagent-delivery` to implement this plan task-by-task after explicit
> user authorization. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **Status: implemented locally 2026-12-27** (D98 user-adjudicated one by one,
> 4/4 on 2026-12-27; timestamp/code-location link extension user-adjudicated
> 3/3 on 2026-12-27). L1-L5 landed locally with N28-N40 observed red/green;
> evidence in
> [`docs/governance/logging-contract-evidence.md`](../../governance/logging-contract-evidence.md).
> Follow-up log presentation/task-block/live-output adjudications
> user-adjudicated 3/3 on 2026-12-27; F2 design adjudications (streaming API,
> coverage boundary, golden normalization) user-adjudicated 3/3 on 2026-12-27;
> F1/F2 implementation-design adjudications (structured link segments, raw
> streaming chunk boundary) user-adjudicated 2/2 on 2026-12-27; **F1 and F2
> implemented locally 2026-12-27** with N41-N49 observed red/green and evidence
> updated in
> [`docs/governance/logging-contract-evidence.md`](../../governance/logging-contract-evidence.md).
> No push/public tag/release or remote CI claim is made by this plan.

**Goal:** Make human-readable logs derive severity and stream from structured
operation events instead of text substrings, and automatically test the log
contract for every supported action across all public examples and the root
self-host workspace.

**Architecture:** Keep `schemas/events.schema.json` and NDJSON/provenance as the
single machine contract. Add a pure `Event -> LogRecord -> human line/style`
projection in `polyorch-core` with no UI or new dependency, then consume it from
`tui_exec`/`tui_fullscreen`. Build a declarative `example x target x action`
log-contract test matrix from example manifests/`describe`/shared action
metadata: hermetic fake tools are the required gate, normalized goldens guard
human format, and an optional real-tool smoke script records missing
tools/network as `blocked`, never as passed. Human logs also carry event UTC
timestamps and structured in-TUI links (`ref`/artifact/log/provenance and
validated `detail.location` code jumps, keyboard-reachable) without changing
the frozen machine schemas.

**Spec:** D98 in `.agents/memorys/decisions.md` (user-adjudicated one by one,
4/4). No separate DESIGN document is needed; the contract and test matrices are
below.

## Adjudication Results (user-adjudicated one by one, 2026-12-27)

| # | Decision | Key note |
|---|---|---|
| 1 | **A** — structured severity and color semantics | Severity drives presentation: error red, warning yellow, success green, notice/info/log default; child `stderr` keeps stream semantics; `--no-color` retains explicit `warning`/`error` text; release-guard warnings remain visible; NDJSON/provenance unchanged |
| 2 | **A** — one shared projection layer | Shared `Event -> LogRecord -> text/style` used by TUI, line mode, tests and future exports; no TUI-only string patch; no logging/telemetry framework dependency |
| 3 | **A** — declarative all-example log matrix | Derive cells from example manifests, `describe`, and shared action metadata; hermetic fake-tool gate + invariants + normalized golden + coverage guard; real-tool smoke is a separate optional layer |
| 4 | **A** — full scope with honest blocked smoke | Cover all `examples/tutorial` targets/actions, `examples/cpp-deps` two targets, and root `target:self`; new examples enroll automatically; missing tools/network/legacy state are explicit `blocked`; release warnings visible; no log filter UI in this change |

### 2026-12-27 Timestamp and Code-Location Links (user-adjudicated one by one, 3/3)

| # | Decision | Key note |
|---|---|---|
| 5 | **A** — timestamp display | Every human log line displays full UTC date-time from the event envelope's RFC3339 `timestamp` (e.g. `2026-12-27T12:27:15Z`); persistent events/logs remain full RFC3339; no render-time/local-timezone substitution; missing/invalid timestamp uses explicit fallback token |
| 6 | **A** — code-location data source | Use existing free-form `diagnostic.detail.location` (`path`, 1-based `line`, 1-based `column`, optional end fields) populated from real adapter spans (Cargo/rustc primary span first); never parse arbitrary child text into trusted links; no machine schema/registry changes |
| 7 | **A** — link interaction and safety | In-TUI structured `LogLink` hit regions plus keyboard navigation/activation; ref/artifact/log/run/provenance/code targets; OSC 8 deferred to future optional output; only trusted validated workspace-relative links, never raw ESC/OSC from child output; code jump opens read-only preview subject to existing `Ctrl-E` edit gate |

### Decision 1 detail: severity and style contract

- Diagnostic severity comes from `diagnostic.severity` (`error`, `warning`,
  `note`, `help`) on `taskDiagnostic` and `runFinished.diagnostics`; never from
  substrings such as `diagnostic`, `failed`, or `success`.
- Required human style mapping:
  - `error` diagnostic -> red; no-color bold + textual `error` token.
  - `warning` diagnostic -> yellow; no-color textual `warning` token (no red).
  - `note` / `help` -> default style; severity token still rendered in diagnostic
    lines so logs remain self-describing without color.
  - `taskLog` stream `stderr` -> yellow/stream style; `stdout` -> default.
    The line preserves the stream token (`stdout`/`stderr`) so no-color and
    file captures stay unambiguous.
  - Lifecycle success (`taskFinished`/`runFinished` status `success`/
    `success_with_skips`) -> green, and failure/cancel/timeout terminal state ->
    red; normal `taskLog`/`artifact`/`raw` lines stay default.
- Release-guard warnings (`POLYORCH_RELEASE_UNTRACKED_FILE`,
  `POLYORCH_RELEASE_DIRTY_WORKTREE`, `POLYORCH_RELEASE_NO_GIT`, and any other
  warning diagnostic) remain visible as warning; they are not filtered or
  suppressed.
- `--no-color` / non-TTY / `TERM=dumb` never emit foreground colors; semantic
  text tokens and bold where already used remain. Existing terminal sanitization
  and secret redaction remain mandatory.

### Decision 2 detail: shared projection boundary

- New pure module `polyorch-core::event_log` (proposed file
  `crates/polyorch-core/src/event_log.rs`, re-exported by `lib.rs`) owns:
  - `LogSeverity { Error, Warning, Note, Help, Success, Info }` (diagnostic
    values map directly from existing `polyorch_core::diag::Severity`, never
    re-parsed from text)
  - `LogTone { Error, Warning, Success, Normal }` (pure display class; TUI maps
    tone to color/bold, core tests assert tone without ratatui dependency)
  - `LogKind { RunStarted, TaskStarted, TaskLog, TaskDiagnostic, TaskArtifact,
    TaskFinished, RunFinished, Raw }`
  - `LogStream { Stdout, Stderr, None }`
  - `LogLink { kind, label, target }` with target variants `Ref`/`Artifact`/
    `Log`/`Run`/`Provenance`/`Code { path, line, column }`
  - `LogRecord { kind, severity, tone, stream, timestamp, task_id, ref_, verb,
    code, text, links }`
  - `project_event(&Value) -> Vec<LogRecord>` (one event may produce multiple
    lines, e.g. multiline `taskLog` or `runFinished` diagnostics)
  - `format_record(&LogRecord) -> String` canonical human line grammar.
- `tui_exec::render_event_line` delegates to this module; `tui_fullscreen`
  stores `LogSeverity`/`LogKind`/`LogStream` in `LogEntry` and maps style from
  those fields. `classify_log_kind` is deleted from the event path. Narrow
  explicit prefixes (`error `, `warning `, `stderr:`) may remain only for
  UI-originated status lines, never for event JSON or arbitrary child text.
- Canonical human line grammar (subject to unit/golden tests, not machine
  schema):
  - Every line starts with `<timestamp> ` (event timestamp, e.g.
    `2026-12-27T12:27:15Z `; raw fallback uses `- `).
  - `diagnostic <severity> <task> [ref=<ref>] [verb=<verb>] <code>: <message>`
    and `diagnostic <severity> <code>: <message>` for run-level diagnostics.
  - `log <task> <stream> [ref=<ref>] [verb=<verb>]: <text>` for child streams.
  - Lifecycle/artifact/run lines keep the existing field names and ordering;
    diagnostic severity token/format, timestamp prefix, trusted link metadata
    and typed style projection are new. Link labels are appended/embedded only
    from structured fields (e.g. `↗ ref`, `↗ log`, `↗ path:line:col`).
- Malformed JSON, unknown event types, or diagnostic objects missing/invalid
  severity fall back to a sanitized raw `event: <raw>` record with default
  style (no guessed red/green); never drop the line.

### Decision 3 detail: declarative log contract matrix

- New integration test `crates/polyorch-cli/tests/example_log_matrix.rs`
  discovers workspaces from `examples/*/polyorch.toml` plus root
  `polyorch.toml` (self-host target), copies each into a temp directory ignoring
  `.pixi`/`.polyorch`/`polyorch.lock`/`dist`, and enumerates targets/actions
  from `describe <selector> --json` (or the shared action metadata used by
  describe). Standard enabled verbs and bound custom actions are execution cells;
  disabled standard verbs are capability cells asserting `enabled=false` plus a
  truthful reason and no execution.
- Every execution cell runs through deterministic fake tools on `PATH`:
  - shared fake `pixi` materializes a fake active env and emits `shell-hook`
    JSON; fake `cmake`/`ctest`, `cargo`, `uv`, `pnpm`, `dotnet` implement the
    minimal adapter contracts needed to succeed (including fake CMake SDK files
    for pack/install, fake crate output for Cargo pack, and expected artifact
    outputs for language pack) and emit deterministic stdout/stderr canaries.
  - `cpp-deps` provider cells additionally use fake `vcpkg` and `conan` profiles
    that write the expected dependency prefix trees and toolchain files plus
    fake provider logs; the temp copy pre-seeds the minimal managed-vcpkg
    tool/root state expected by config `tool = "managed"` (mirroring existing
    D94/D96 provider fixtures), and fake `pixi` covers `env.pixi` if that
    binding is selected. Provider events/logs are included in the same
    lifecycle/attribution/log-file/projection assertions; real provider network
    behavior remains L4 smoke/blocked.
  - Fake tools deliberately emit lines containing `success`/`failed` words and
    stderr lines to prove style/severity is field-driven, not substring-driven.
- Action enumeration must read `describe` `actions[].enabled`/`reason` (not the
  raw adapter `verbs` list) so disabled install/deploy/custom rows are recorded
  as capability cells with no execution; custom bound actions are generic
  execution cells requiring a fake profile or an explicit coverage-guard failure
  with an actionable message.
- For each cell assert:
  1. **Stream contract:** child stdout is NDJSON only (every non-empty line is a
     JSON object; no ANSI/impure human text), stderr is human diagnostics only,
     terminal event is `runFinished` and `exitCode` matches process exit.
  2. **Lifecycle contract:** one `runStarted`; every `taskStarted` has a matching
     `taskFinished`; terminal status/exit/counts are consistent; skipped/failed
     paths only occur through the expected action graph.
  3. **Attribution contract:** target-action task events carry the canonical
     `ref` (`target:<id>#<verb>`) and `verb`; `taskLog`/`taskDiagnostic`/
     `taskArtifact` carry `taskId` plus ref/verb when action-scoped; `taskLog`
     carries `stream`.
  4. **Diagnostic contract:** every diagnostic has code/severity/message with
     valid severity; no warning/error severity is mislabeled; release warnings
     from the non-git temp workspace are present as warnings.
  5. **Projection contract:** applying `polyorch_core::event_log::project_event`
     to the emitted events yields the expected normalized rendered lines,
     timestamp prefixes, links and style classes (warning not error, stderr
     stream, success lifecycle, raw fallback); no line contains unconverted
     JSON or unsanitized control bytes; the deterministic Cargo failure fixture
     emits a structured error span mapped to failure diagnostic
     `detail.location`, exercising Code link projection and the failed/skip
     golden rows, while success-cell compiler warnings remain plain log text
     without fake links.
  6. **Log-file contract:** every `taskLog` path is written under
     `.polyorch/runs/<runId>/logs/` and exists with expected redacted content;
     no log path escapes the private run directory.
  7. **Cleanup/owner contract:** clean actions remove only adapter-owned outputs
     and emit a successful terminal record; pack/install destinations are
     reported in artifacts/outputs with digests/provenance where applicable.
- Normalize nondeterminism before golden comparison: replace temp workspace
  root with `<workspace>`, run id with `<runId>`, timestamps with `<ts>`, and
  drop `durationMs`/plan digests; normalize link targets to workspace-relative
  `<workspace>/...` or node refs; keep event order, types, statuses, refs,
  verbs, severities, streams, diagnostic codes/messages (normalized paths),
  links and rendered text lines. Store the canonical report in
  `tests/golden/log-contract/examples.json` (or one JSON per workspace if size
  warrants). Refresh command is explicitly documented and reviewed; tests fail
  on drift.
- Coverage guard: compare discovered workspace/target/action cells against both
  executed cells and golden keys. Any missing/new/stale cell fails with the
  exact `<workspace>:<target>:<verb>` identifier. New examples therefore enter
  the matrix automatically; a new target/action cannot silently pass without
  being run.
- Target coverage in this plan:
  - `examples/tutorial`: `cpp` (configure/build/test/pack/clean/run/install),
    `rust`/`dotnet`/`python`/`node_js`/`node_ts`
    (build/test/pack/clean/run) plus disabled `deploy` capability rows;
  - `examples/cpp-deps`: `cpp_vcpkg`/`cpp_conan` configured verbs, disabled
    `install` without prefix, and blocked/deferred real-tool smoke marker;
  - root workspace `target:self` (Cargo build/test/pack/clean/run) in a temp
    copy/fake-tool cell.
- Skip no cells; no new `#[ignore]` or environment-gated Rust test may hide a
  required cell. The matrix is designed for fast lane (process invocations, no
  PTY session per cell); projection/PTY tests below cover human screen
  rendering.

### Decision 4 detail: real-tool smoke and visibility policy

- New optional `scripts/ci/test-examples-real.sh` (not part of the hermetic
  Rust gate) accepts `tutorial`, `cpp-deps`, `self`, or `all` (default `all`),
  copies workspaces to fresh temp directories, checks required tools up front,
  and runs only supported actions.
- Per-cell output is explicit `PASS`, `FAIL`, or `BLOCKED` with exact
  command/tool/network reason. Exit status is nonzero on any `FAIL`; `BLOCKED`
  rows are reported separately and never counted as `PASS`. `--require-all`
  turns `BLOCKED` into nonzero for environments claiming full real coverage;
  `--self-test` plants a missing tool and asserts it is reported `BLOCKED` (not
  `PASS`) without touching workspace state.
- Release-guard warning visibility is unchanged from D97: dirty/untracked/no-git
  states emit warning diagnostics and downgrade provenance to dev/unverified;
  display is yellow warning, never hidden. No log filter/level/grouping UI is
  added in this plan; future filters/CI annotations/external sinks can consume
  `LogRecord` in v2/v3+.

### Decision 5 detail: timestamp

- `LogRecord` carries `timestamp: Option<String>` copied verbatim from the
  event envelope `timestamp`; `format_record` prefixes every human line with
  `<timestamp> ` when present and valid RFC3339 UTC, and `- ` for the raw/
  malformed fallback or non-event UI/status lines (for example child error
  text delivered as `UiEvent::Line`, or `service_running` exit status text).
  Events schema normally guarantees the field for event-derived lines.
- Do not use current wall-clock time, local timezone, locale formatting, or
  `durationMs` as display timestamps for event lines, and do not fabricate a
  timestamp for non-event UI lines (`- ` is the honest fallback). All
  event-derived human lines (TUI, plain log lines, rendered golden projections)
  use the same UTC string; `events.ndjson`/provenance keep the full machine
  field unchanged.
- Golden normalization replaces the prefix token with `<ts>` while tests
  separately assert UTC format/presence and deterministic ordering.

### Decision 6 detail: code-location data and adapter wiring

- `Diagnostic.detail` may carry an optional structured location object
  `{"location":{"path":"relative/file","line":N,"column":N}}` with optional
  `endLine`/`endColumn`; line/column are 1-based. This uses existing
  `detail` free-form support and keeps `schemas/events.schema.json`,
  `schemas/diagnostics.schema.json`, `schemas/diagnostics.json` registry and
  NDJSON fields unchanged.
- Projection accepts a link only for a normalized workspace-relative path
  (no absolute path, no `..`, no NUL/control/newline, non-empty line/column);
  activation re-validates via the safe-fs/workspace confinement layer and
  rejects missing/symlink/outside targets. Invalid/missing location degrades to
  plain text, never guesses.
- Adapter wiring (no new diagnostic codes): extend the internal
  `NativeDiagnostic` carrier with an optional, serde-defaulted/skipped-when-none
  structured location; Cargo deterministically selects the primary rustc JSON
  span (`is_primary == true`, otherwise first span with a file) and maps
  `file_name`, `line_start`, `column_start`, `line_end`, `column_end` into it;
  CMake/language adapters populate only where their native output is
  structured. Carry compiler diagnostics through the execution result, emit
  their rendered/redacted text as task log lines, and attach the primary
  structured location to the already-registered adapter failure diagnostic
  `detail.location` when a build/test fails (existing
  `POLYORCH_ADAPTER_*_BUILD_FAILED` code); compiler warnings remain rendered
  log text without fake links unless an already-registered diagnostic code
  owns them. Do not invent unregistered diagnostic codes or schema/registry
  entries.

### Decision 7 detail: in-TUI links, keyboard parity, and safety

- Add `LogLink { kind, label, target }` to `LogRecord`: target variants
  `Ref { selector, verb? }`, `Artifact { rel }`, `Log { rel }`,
  `Run { rel }`, `Provenance { rel }`, `Code { path, line, column }`.
  Links are generated only from trusted structured event/diagnostic fields
  after sanitization/redaction; display label remains readable plain text
  (for example `↗ src/main.cpp:4:9`, `↗ log`, `↗ ref`).
- TUI stores link hit regions per rendered wrapped row; mouse click and
  keyboard (`n`/`p`/`Enter` or documented equivalent, working under
  `--no-mouse`) activate the same target. `Ref` selects the Workspace
  target/action/details; `Artifact`/`Log`/`Run`/`Provenance` open a read-only
  Main preview; `Code` opens the workspace file preview and scrolls/clamps to
  the validating line/column. Activation failures (missing/escaping/symlink
  path, stale location) report a status error without crashing or following
  outside the workspace; protected/read-only and `Ctrl-E` editing gates stay
  intact.
- Raw child output containing ESC/OSC 8 sequences is sanitized and never
  emitted as a terminal hyperlink; OSC 8 output is deferred to v2/v3 optional
  work on top of the same `LogLink` model.

## Global Constraints

- Branch `next`; all tracked artifacts English (C4); no push, public tag/release,
  or remote CI claim; C9 commit shape only if a commit is requested.
- Do not change `schemas/events.schema.json`, `schemas/diagnostics.json`,
  `schemas/provenance.schema.json`, NDJSON fields, exit codes, diagnostic codes,
  or provenance behavior. No new crate dependency, no third-party logging
  framework, no new `#[ignore]`, no weakened existing tests. Timestamp/link
  support uses existing event fields and `detail.location` only.
- No untrusted child/log text is ever turned into a link or OSC 8 escape;
  link paths stay workspace-relative and safe-fs checked; no local-time/
  render-time timestamp substitution.
- Preserve D96/D97 state safety, secret redaction, terminal sanitization,
  bounded log buffer, and existing lifecycle/pre-task fallback behavior.
- Release guard warnings stay visible; never stage fake `release` provenance or
  hide dirty/untrusted state.
- All negative proofs are observed red with the planted defect and restored
  green; record exact commands/outcomes in evidence
  (`docs/governance/logging-contract-evidence.md`, proposed).
- Blocked real-tool smoke must be recorded honestly and never marked passed.
- Keep docs/plan/status/decisions/goldens synchronized; refresh generated
  context/index layers via their scripts; no hand-editing generated files.

## Baseline Defects and Gaps (audit-confirmed, in scope)

- `crates/polyorch-core/src/release.rs:267`, `:284` produce
  `POLYORCH_RELEASE_UNTRACKED_FILE` / `POLYORCH_RELEASE_DIRTY_WORKTREE` with
  `Severity::Warning`; `release.rs:584-601` tests assert warning severity.
- `crates/polyorch-cli/src/tui_fullscreen.rs:1447-1464` `classify_log_kind`
  maps any `diagnostic ` line to `LogKind::Error`, so warnings render red.
- `crates/polyorch-cli/src/tui_exec.rs:421-436`, `:504-510` drop diagnostic
  severity while rendering `taskDiagnostic` and `runFinished` diagnostics;
  consumers cannot recover warning vs error from rendered text.
- `taskLog` stderr renders as `log <task> stderr ...`, which does not match the
  `stderr:` prefix rule in `classify_log_kind`; child stderr is not styled as
  stderr. Conversely, `contains(" failed ")` / `contains(" success ")`
  substring heuristics can miscolor ordinary child output.
- Existing tests cover event rendering examples and some fixture actions, but
  there is no declarative all-example x target x action log contract matrix,
  no normalized rendered-log golden, and no coverage guard for new actions.
- Optional real-tool smoke (`scripts/ci/test-deps-real.sh`) is provider-specific
  and does not cover `examples/tutorial`/root self-host or a uniform
  `PASS/FAIL/BLOCKED` log contract report.

## Implementation Tasks

Execution order: L1 -> L2 -> L3 -> L4 -> L5. Every task includes its tests and
negative-proof hooks before the next task starts.

- [x] **L1 — Core structured event-log projection**
  - Files: `crates/polyorch-core/src/event_log.rs` (new),
    `crates/polyorch-core/src/lib.rs`, inline unit tests or
    `crates/polyorch-core/tests/event_log.rs`.
  - Implement `LogSeverity`/`LogTone`/`LogKind`/`LogStream`/`LogRecord`,
    `project_event(&Value)` and `format_record(&LogRecord)` with the exact
    formatting/tone contract above; map diagnostic severity via
    `diag::Severity`; sanitize and preserve raw fallback; never infer severity
    from substrings.
  - Tests: `event_log_projections_cover_all_event_types_and_severities` (all
    seven event types + fallback, multiline taskLog, run-level diagnostics),
    `event_log_diagnostic_severity_token_and_stream_fields` (warning/error/note/
    help tokens; stdout/stderr), `event_log_timestamp_prefix_and_fallback`
    (UTC RFC3339 copied from event; missing/invalid -> `-`; no render-time
    clock), `event_log_tone_matrix` (error->Error, warning->Warning, success
    lifecycle->Success, notice/help/log/stderr rules), `event_log_raw_fallback_and_sanitization`
    (ESC/control/bidi stripped, malformed/unknown event raw),
    `event_log_substrings_never_change_classification` (child text containing
    `success`/`failed` stays Normal tone), and
    `event_log_link_projection_and_validation` (ref/artifact/log/run/
    provenance links; valid `detail.location` -> Code link; absolute/`..`/
    control/invalid line-column rejected, no link generated). TUI color and
    interaction mapping are covered in L2.
  - Command: `cargo test -p polyorch-core --locked event_log`.
  - Negative proofs: **N28** (make every diagnostic project as `Error` or drop
    severity -> core/TUI warning tests fail), **N37** (drop/replace timestamp ->
    timestamp tests fail), **N38** (accept unsafe location into link -> link
    validation tests fail).

- [x] **L2 — CLI/TUI integration and warning/error/no-color regression tests**
  - Files: `crates/polyorch-cli/src/tui_exec.rs`,
    `crates/polyorch-cli/src/tui_fullscreen.rs`,
    `crates/polyorch-cli/src/tui_fullscreen/tests.rs`,
    `crates/polyorch-cli/src/tui_exec.rs` tests (or `tests/tui_exec.rs` where
    PTY is required), `crates/polyorch-cli/src/main.rs` only if module wiring
    needs it, plus adapter/run wiring in
    `crates/polyorch-adapters/src/{lib.rs,cargo.rs,cmake.rs,language.rs,
    process.rs}` and `crates/polyorch-cli/src/run.rs` for structured compiler
    locations (Decision 6, existing diagnostic codes only).
  - Replace event-path formatting/classification with shared projection;
    `LogBuffer` stores structured severity/kind/stream/timestamp/links and
    styles from them; UI-originated status lines use explicit `error`/`warning`
    constructors or narrow explicit prefixes (remove substring heuristics).
    Keep `--no-color` bold/text semantics and terminal sanitization.
  - Add TUI link hit regions and keyboard activation (`n`/`p`/`Enter` or
    documented equivalent; `--no-mouse` works); ref selects Workspace node/
    action; artifact/log/run/provenance/code opens read-only Main preview;
    code jump scrolls/clamps to validated location; failures show status error;
    edit gate/protected paths unchanged; no OSC 8 emission in v1.
  - Extend `NativeDiagnostic` with optional structured location; Cargo maps
    primary rustc span; carry compiler diagnostics into execution results,
    emit rendered redacted lines and attach primary location to existing
    adapter failure diagnostic `detail.location` on failure; no registry/code
    additions.
  - Tests:
    `render_event_line_covers_all_events_and_fallbacks` updated to assert
    canonical grammar and severity tokens;
    `warning_diagnostic_renders_yellow_and_error_red` (color cell fg +
    no-color text/bold);
    `run_finished_release_guard_warnings_stay_warning_not_error` (synthetic
    `runFinished` event with exact `POLYORCH_RELEASE_UNTRACKED_FILE`/
    `POLYORCH_RELEASE_DIRTY_WORKTREE` warning diagnostics plus a non-git temp
    workspace producing `POLYORCH_RELEASE_NO_GIT`);
    `task_log_stderr_stream_and_success_substring_style` (stderr yellow,
    stdout default even with `success`/`failed` words);
    `no_color_keeps_textual_severity_and_no_ansi` (all cells no fg, warning/error
    tokens present, sanitized);
    `ui_status_lines_use_explicit_records` (UI-only lines use `- ` timestamp,
    not wall-clock fabrication);
    `log_links_mouse_and_keyboard_jump_ref_artifact_log_and_provenance`;
    `log_link_code_jump_opens_readonly_preview_and_respects_edit_gate`;
    `log_link_hit_regions_survive_wrap_scroll_and_resize`;
    `log_links_reject_escape_control_and_osc_payloads`;
    `log_link_activation_rejects_missing_symlink_and_outside_file`;
    `log_links_follow_redacted_sanitized_text`;
    `log_link_keyboard_help_and_footer_documented`;
    `cargo_compiler_span_maps_to_failure_diagnostic_detail_location` (adapter +
    CLI event test with fake cargo JSON spans; includes redacted taskLog
    rendering and failure diagnostic `detail.location`);
    `timestamp_prefix_renders_utc_full_date`.
  - PTY: add `tty_fullscreen_release_warning_and_stderr_log_projection` in
    `crates/polyorch-cli/tests/tui_exec.rs` running a success target in a temp
    non-git workspace, asserting warning text is visible with `warning` token
    and success status/exit remains successful (no false failed/error row), and
    a target emitting child stderr shows the stream text without being marked
    failed.
  - Commands: `cargo test -p polyorch-cli --locked --bin polyorch` (all bin
    unit tests, including the new log/color/no-color cases; individual filters
    named in the test comments) plus `cargo test -p polyorch-cli --locked
    --test tui_exec tty_fullscreen_release_warning`.
  - Negative proofs: **N29** (restore `stderr:`-only/`failed`/`success`
    substring heuristics -> stderr/substring tests fail), **N30** (drop
    no-color textual severity token -> no-color test fails), **N35** (hide/
    suppress release diagnostics -> release warning test fails), **N37**
    (drop timestamp/use local render time -> timestamp tests fail), **N38**
    (accept `../`/absolute/control/OSC location into links -> link security
    tests fail), **N39** (make links mouse-only or bypass edit gate -> keyboard/
    edit-gate jump tests fail), **N40** (drop rustc span extraction/location
    emission -> compiler location link test fails).

- [x] **L3 — Declarative all-example log contract matrix and normalized goldens**
  - Files: `crates/polyorch-cli/tests/example_log_matrix.rs` (new helper
    profiles inline; may add `crates/polyorch-cli/tests/support` only if
    needed), `tests/golden/log-contract/examples.json` (new; or per-workspace
    split), `docs/tests`/developer docs update for refresh command (actual path
    chosen during implementation; update `docs/derived/cli.md` in L5).
  - Implement workspace/target/action discovery from manifests/describe/shared
    metadata, temp-copy setup, fake-tool profiles for CMake/Cargo/Pixi/uv/pnpm/
    dotnet, matrix assertions (stream/lifecycle/attribution/diagnostic/
    projection/log-file/cleanup invariants), normalization, golden compare and
    coverage guard.
  - Golden refresh: `POLYORCH_UPDATE_LOG_GOLDENS=1 cargo test -p polyorch-cli
    --locked --test example_log_matrix` (documented in test header/docs); no
    silent auto-write in normal CI.
  - Tests: `all_example_actions_match_log_contract_matrix`,
    `example_action_matrix_coverage_is_complete`,
    `example_action_log_goldens_match_normalized_contract`,
    `disabled_example_actions_report_truthful_reason_without_execution`, and
    `example_action_failure_and_skip_log_contract` (inject deterministic fake
    tool failure on one prerequisite per example/adapter group and assert
    failed/skipped lifecycle, `POLYORCH_TASK_SKIPPED` warning tone/text,
    downstream skipped action still has ref/verb/reason, no install/run
    execution, and normalized failed/skip golden records).
  - Commands: `cargo test -p polyorch-cli --locked --test
    example_log_matrix`; verify runtime budget in fast lane (target < 30 s
    locally; report measured time).
  - Negative proofs: **N31** (remove one action from matrix execution while
    coverage guard active -> coverage test fails), **N32** (suppress `ref`/`verb`
    on a task event or skip writing a log path -> contract matrix fails),
    **N33** (perturb canonical rendered log format without golden update ->
    golden test fails), **N36** (drop failure/skipped lifecycle rows from the
    failure fixture -> `example_action_failure_and_skip_log_contract` fails).

- [x] **L4 — Optional real-tool example smoke with explicit blocked policy**
  - Files: `scripts/ci/test-examples-real.sh` (new; reuse the fresh-temp-copy
    pattern from `scripts/ci/test-deps-real.sh`), optional evidence notes in
    `docs/governance/logging-contract-evidence.md` (created in L5).
  - Implement selectors `tutorial|cpp-deps|self|all`, tool preflight,
    per-cell `PASS`/`FAIL`/`BLOCKED` reporting, `--require-all`, and
    `--self-test` (plant missing tool; assert `BLOCKED`, never `PASS`; assert
    unknown selector exits nonzero and `--require-all` turns blocked cells into
    nonzero). `cpp-deps` real vcpkg/Conan and root legacy-state blockers must
    be reported with exact command/error and not mark cells passed.
  - Self-test command: `bash scripts/ci/test-examples-real.sh --self-test`
    (includes selector/require-all/blocked assertions); optional real invocation
    recorded in evidence with exact environment/blocked output.
  - Negative proof: **N34** (make missing-tool path print/count `PASS` -> script
    self-test fails).

- [x] **L5 — Documentation, evidence, status, gates and final acceptance**
  - Files: `docs/derived/cli.md` (log severity/stream/no-color/release-warning
    contract, UTC timestamp display and `- ` fallback for non-event lines,
    TUI link keys/mouse behavior and `detail.location` limits, and example
    matrix description), `docs/plans/README.md` (plan entry status),
    `docs/governance/logging-contract-evidence.md` (new local
    evidence/limits/negative proofs), `.agents/memorys/status.md` (local
    result/tests/limits), generated context-budget/agents layers via scripts.
  - Record exact commands/results and honest limits; update `docs/plans/README.md`
    status to implemented locally only after all acceptance items and negative
    proofs pass.
  - Final verification command set:
    `cargo fmt --all -- --check`,
    `cargo test --workspace --locked`,
    `cargo clippy --workspace --all-targets --locked -- -D warnings`,
    `bash scripts/check.sh --strict`,
    `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}`,
    plus targeted matrix/self-test commands above.

## Definition of Done and Blocked-Smoke Policy

A task is done only when:
1. Code/tests implement every behavior in the task including raw fallback,
   no-color, sanitization, warning/error boundary, and cleanup paths.
2. Named tests assert every row in the Traceability Matrix and are observed
   failing before fix where practical, then passing.
3. Its negative proofs are observed red with the planted defect and restored
   green, with exact commands/outcomes recorded in evidence.
4. Affected docs/goldens/status/evidence are synchronized; no schema change,
   no dependency, no weakened/deleted tests, no new `#[ignore]`.
5. Targeted tests pass first; final `cargo fmt --all -- --check`,
   `cargo test --workspace --locked`, clippy, `bash scripts/check.sh --strict`,
   and all six CI lanes pass.
6. Real-tool smoke unable to run due to missing tools/network/legacy state is
   recorded as `blocked` with exact command/error and is never marked passed;
   deterministic fake-tool matrix still covers the code path.

## Test and Acceptance Traceability Matrix

| D98 requirement / task | Required automated tests | Key assertions | Negative proof / command |
|---|---|---|---|
| L1 structured projection | `polyorch-core` event_log unit tests | All event types/severities/tones/streams/timestamps/links/fallback; severity tokens; UTC date prefix; link validation; sanitization; substring independence | N28/N37/N38; `cargo test -p polyorch-core --locked event_log` |
| L2 TUI/CLI warning/error, no-color, timestamps and links | `tui_exec` + `tui_fullscreen/tests.rs` + PTY + adapter/run location wiring | Warning yellow not red; release warnings visible; stderr stream style; stdout `success`/`failed` words default; no-color text tokens/no ANSI; UI status explicit and `- ` timestamp; timestamp full UTC; ref/artifact/log/run/provenance/code links with keyboard parity/help, hit regions, edit gate, redaction/security/missing-symlink rejection | N28/N29/N30/N35/N37/N38/N39/N40; `cargo test -p polyorch-cli --locked --bin polyorch` + `--test tui_exec tty_fullscreen_release_warning` + adapter/CLI location tests |
| L3 example action matrix | `example_log_matrix.rs` | All tutorial/cpp-deps/root self discovered cells covered; NDJSON purity; lifecycle/ref/verb/stream/severity/timestamp/logPath/link/projection invariants; normalized golden; disabled capability rows; coverage guard; deterministic failure/skip log rows | N31/N32/N33/N36/N37/N38/N40; `cargo test -p polyorch-cli --locked --test example_log_matrix` |
| L4 real-tool smoke policy | `test-examples-real.sh --self-test` + real run record | Selector validation; `PASS`/`FAIL`/`BLOCKED` exact reasons; blocked never counted passed; `--require-all` semantics; temp workspace isolation | N34; `bash scripts/ci/test-examples-real.sh --self-test` |
| L5 docs/evidence/gates | full gate chain + doc sync | Evidence records commands/results/limits; plans/status/generated layers fresh; six lanes pass; no new deps/schema changes | Full acceptance gate below |

### Explicit Coverage Check Against the Request

- **All public examples:** `examples/tutorial` (6 targets, ~32 supported
  actions), `examples/cpp-deps` (2 targets including disabled `install` and
  blocked real vcpkg/Conan path), root `target:self` (Cargo). Discovery is
  manifest-driven so future examples/targets/actions fail the coverage guard
  until enrolled.
- **All actions:** every enabled standard/custom action is an execution cell;
  every disabled standard action is a capability row with truthful reason and
  no-execution assertion; configure/build/test/pack/clean/run/install/disabled
  deploy cases are all represented, plus deterministic prerequisite-failure and
  skipped-downstream rows so error/skip/warning log semantics are not only
  covered on successful runs. `cpp-deps` execution cells use fake provider
  profiles (including managed-vcpkg seed state) before falling back to L4
  blocked real smoke.
- **All log output layers:** machine NDJSON events (stdout purity/lifecycle/
  attribution/diagnostics/log paths), human projection lines/styles/timestamps/
  links (L1/L2 unit + TUI cell/hit/key tests + representative PTY), normalized
  golden snapshots per matrix cell, and optional real-tool output smoke with
  explicit blocked honesty; code-location links cover structured Cargo/rustc
  spans first and degrade plain text otherwise.
- **Not covered hermetically by design:** actual network/tool behavior of
  vcpkg/Conan and host legacy-state materialization in root dogfood; these are
  explicitly `BLOCKED` in L4/evidence, never claimed passed. No per-action PTY
  session is run for all 32 cells (process cost); PTY covers representative
  warning/error/stderr/release-warning screen behavior while shared projection
  unit tests cover every event shape and matrix projection covers every event
  instance.

## Verification Matrix

| Check | Command | Pass criterion |
|---|---|---|
| Core projection tests | `cargo test -p polyorch-core --locked event_log` | rc=0; all event types/severities/timestamps/links/fallback/sanitization pass |
| CLI/TUI targeted tests | `cargo test -p polyorch-cli --locked --bin polyorch` + `cargo test -p polyorch-cli --locked --test tui_exec tty_fullscreen_release_warning` | rc=0; warning/style/no-color/release/timestamp/link/keyboard/hit/edit-gate tests pass |
| Compiler location wiring | `cargo test -p polyorch-adapters --locked --test cargo_adapter` + `cargo test -p polyorch-cli --locked --test target_actions` | rustc primary span maps to existing failure diagnostic `detail.location`; no registry/schema change |
| All-example log matrix | `cargo test -p polyorch-cli --locked --test example_log_matrix` | rc=0; all cells + failure/skip rows + coverage + golden pass; measured fast-lane budget recorded |
| Real-tool policy self-test | `bash scripts/ci/test-examples-real.sh --self-test` | rc=0; missing tool is `BLOCKED`, never `PASS` |
| Workspace tests | `cargo test --workspace --locked` | rc=0; all existing + new tests pass |
| Format/clippy | `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets --locked -- -D warnings` | rc=0 |
| Governance | `bash scripts/check.sh --strict` | all legs pass (`fail=0`) |
| CI lanes | `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}` | all six pass locally; blocked real smoke recorded honestly |
| Docs/evidence | doc/golden/context-budget scripts via `check.sh --strict` | fresh generated layers; evidence/status/plan links valid |

## Negative Proof Matrix (observe red then restore green)

| # | Temporary planted defect | Expected red | Restored green |
|---|---|---|---|
| N28 | Project every diagnostic as `Error` or drop diagnostic `severity` during rendering | L1 severity projection + L2 warning/color tests fail | pass |
| N29 | Restore `stderr:`-only / `failed` / `success` substring log classification | L2 stderr/substring tests fail | pass |
| N30 | Drop `warning`/`error` textual severity token in no-color output | L2 no-color test fails | pass |
| N31 | Remove one discovered example action from execution/coverage while guard active | `example_action_matrix_coverage_is_complete` fails | pass |
| N32 | Suppress `ref`/`verb` on a task event or skip writing a task log path | `all_example_actions_match_log_contract_matrix` fails | pass |
| N33 | Change canonical rendered log grammar without golden update | `example_action_log_goldens_match_normalized_contract` fails | pass |
| N34 | Make missing-tool smoke path print/count `PASS` | `test-examples-real.sh --self-test` fails | pass |
| N35 | Hide/suppress release-guard warning diagnostics from TUI projection | L2 release warning test fails | pass |
| N36 | Drop failure/skipped lifecycle rows from deterministic failure fixture | `example_action_failure_and_skip_log_contract` fails | pass |
| N37 | Drop timestamp from human projection or substitute local/render time | `event_log_timestamp_prefix_and_fallback` / `timestamp_prefix_renders_utc_full_date` fail | pass |
| N38 | Accept absolute/`..`/control/OSC/missing/symlink/outside location as a link | `event_log_link_projection_and_validation` / `log_links_reject_escape_control_and_osc_payloads` / `log_link_activation_rejects_missing_symlink_and_outside_file` fail | pass |
| N39 | Make links mouse-only or bypass `Ctrl-E` edit gate on jump | keyboard/edit-gate jump tests fail | pass |
| N40 | Drop rustc span extraction, redacted compiler taskLog emission, or failure diagnostic `detail.location` | `cargo_compiler_span_maps_to_failure_diagnostic_detail_location` / matrix link test fail | pass |
| N41 | Reintroduce duplicate target/path suffix on artifact/log/ref lines | inline/dedupe/golden tests fail | pass |
| N42 | Drop task-block indentation/closing summary or reorder task rows | task-block tests fail | pass |
| N43 | Break inline span/hit-region mapping or bypass edit gate/safe-fs | link activation/security tests fail | pass |
| N44 | Re-add duplicate UI final status row in Logs | no-duplicate UI test fails | pass |
| N45 | Disable streaming callback or emit taskLog only after process exit | `cli_live_tasklog_first_chunk_arrives_before_child_exit` / adapter live-stream test fails | pass |
| N46 | Skip line buffering/reassembly or cross-chunk redaction | line/redaction tests fail | pass |
| N47 | Re-emit full output after streaming or drop failure detail | duplicate-emission/failure-detail/log-file tests fail | pass |
| N48 | Make a command adapter silently fall back to default non-stream or drop per-stream/canonical golden assertions | `adapter_run_streaming_overrides_and_default_fallback_contract` / golden normalization test fails | pass |
| N49 | Drop lifecycle/diagnostic events or lose task output under TUI channel backpressure | `live_tasklog_high_volume_no_event_loss_under_channel_backpressure` / PTY high-volume test fails | pass |

## Review Focus

1. **Truthfulness:** warning never red, error never hidden, `--no-color` and
   logs captured to files remain independently readable; release-guard warnings
   remain visible with dev provenance.
2. **Single source:** event machine schema/provenance unchanged; no UI-specific
   severity heuristics for event payloads; projection is pure and deterministic.
3. **Coverage truth:** every discovered example/target/action is executed or
   explicitly capability-checked; no silent skip, no fake `PASS` for blocked
   real tools, no test-only environment gate hiding required cells.
4. **Safety:** sanitization, secret redaction, private log paths, bounded TUI
   buffer, and existing state/lock/action behavior unchanged.
5. **Maintainability:** fake-tool profiles match adapter contracts, golden
   normalization strips only nondeterministic values, refresh workflow is
   explicit and reviewed, and new examples enroll automatically.
6. **Long-term evolution:** `LogRecord` supports future filters/grouping/CI
   annotations/external sinks without changing NDJSON or provenance; no new
   dependency in v1.

## Follow-up Adjudication (2026-12-27, user-adjudicated one by one, 3/3)

| # | Decision | Key note |
|---|---|---|
| 9 | **B** — presentation cleanup + live run output | Inline trusted links instead of duplicate appended paths; stream `taskLog` via existing `run_command_streaming` seam so `run`/build output enters Logs live; split into presentation and live-stream slices; NDJSON schema/provenance/redaction/log files unchanged; raw TTY passthrough rejected |
| 10 | **B** — task-block indented layout | Group `taskStarted` → indented `taskLog`/artifact/diagnostic rows → `taskFinished` summary per task block; task-id keyed/parallel-safe, preserve event order, one linear log with no new filter/tab UI; short inline link markers; avoid duplicate UI final status line |
| 11 | **A** — timestamp display | Keep full UTC RFC3339 prefix on every human log line (dim styling allowed); `- ` fallback for non-event/raw lines; do not reopen D98 item 5 |

Decision numbering note: #9–#11 keep D98 item 8 (timestamp/code-location
extension) reserved in the decision ledger; they are the follow-up items
recorded as 1–3 in the D98 addendum in `.agents/memorys/decisions.md`.

Implementation status: **implemented locally 2026-12-27** (F1 + F2; AI review
follow-up findings folded into the F1/F2 tasks below; local evidence includes
N41-N49 observed red then restored green). No push/release/remote-CI claim.

### F2 Design Adjudications (2026-12-27, user-adjudicated one by one, 3/3)

| # | Decision | Key note |
|---|---|---|
| 12 | **B** — adapter streaming API | Add an explicit `BuildAdapter::run_streaming`-style method with a default delegation to `run`; command adapters override with a shared streaming helper and callback. Keep `RunContext` unchanged; existing `.run()` callers/tests remain compatible. No new dependency/schema. |
| 13 | **A** — streaming coverage boundary | F2 streams external command adapters used by public examples (cmake/cargo/process/python/node/dotnet); QuickJS script tasks and pure internal steps keep end-of-task output and are documented as an explicit boundary; future JS streaming can reuse the same sink shape if separately ruled. |
| 14 | **A** — live taskLog golden normalization | Normalized goldens canonicalize each task's live `taskLog` chunks by stream (stdout before stderr, preserving within-stream order); runtime assertions separately verify per-stream order, no loss/duplication, and stream labels; lifecycle/artifact/diagnostic/run event order remains strict; cross-stream arrival order is documented as non-semantic. |

### F1/F2 Implementation Design Adjudications (2026-12-27, user-adjudicated one by one, 2/2)

| # | Decision | Key note |
|---|---|---|
| 15 | **A** — inline link location model | `LogRecord`/projection exposes structured text segments (plain vs link spans, e.g. `LogSegment`); line mode joins segments; TUI wraps/truncates/redacts spans and maps hit regions directly from segments. No single-string anchor offsets or substring lookup. |
| 16 | **A** — streaming callback granularity | `BuildAdapter` streaming callback receives raw byte chunks (`FnMut(AdapterStream, &[u8])` shape); command adapters only forward chunks and still return full `RunOutcome`; `run.rs` owns per-stream line framing, UTF-8 lossy handling, streaming redaction, bounds/truncation, flush/order rules and `taskLog` event emission. |

### Follow-up Implementation Tasks (planned 2026-12-27)

Execution order: **F1 -> F2**. Both preserve `schemas/events.schema.json`,
NDJSON fields, provenance, diagnostic registry, safe-fs confinement and existing
redaction/cancellation contracts. Re-run the D98 matrix, TUI/PTY suites, fmt,
clippy, `check.sh --strict` and all six lanes after each slice.

- [x] **F1 — Presentation cleanup, inline links and task-block layout**
  - Files: `crates/polyorch-core/src/event_log.rs`,
    `crates/polyorch-cli/src/{tui_exec.rs,tui_fullscreen.rs,tui_fullscreen/tests.rs}`,
    `crates/polyorch-cli/tests/{tui_exec.rs,example_log_matrix.rs,logging_layout.rs}` (new
    `logging_layout.rs` for deterministic log-shape tests),
    `tests/golden/log-contract/*.json`, `docs/derived/cli.md`,
    `docs/governance/logging-contract-evidence.md`, `docs/plans/README.md`,
    `.agents/memorys/status.md` (generated layers via scripts).
  - Formatting contract:
    - Remove duplicate field/target rendering: artifact lines print a short
      locator/id once and make that token the clickable span; task/ref/verb are
      collapsed to a compact task/action token; `taskFinished` log files use a
      short `↗ logs(N)` (or documented equivalent) marker; `runFinished`
      `runDir`/`provenance` are inline clickable tokens rather than full paths
      repeated after the line; no full-path link suffix duplication.
    - `format_record` remains the shared one-line grammar for line mode and
      matrix projection (deduped, short inline markers, no appended duplicate
      targets). Task-block indentation is a full-screen TUI presentation layer
      over `LogRecord`; line mode stays one line per event.
    - Per adjudication #15, link rendering uses structured text segments on the
      projected record (`segments: Vec<LogSegment>`, each `{ text, link:
      Option<LogLink> }`) rather than anchor strings, byte offsets on a mutable
      line, or substring lookup; `format_record` joins the timestamp prefix and
      segment texts for line mode and NEVER appends a separate `"  ↗ ..."`
      suffix; plain UI/raw records use one plain segment; TUI wraps/truncates/
      redacts segments and derives hit regions directly from link spans. Long
      paths use hanging wrap/truncated labels while preserving safe-fs
      activation, keyboard/mouse parity and the `Ctrl-E` edit gate.
    - `LogBuffer` owns bounded per-task block state (open/finished/indent) so
      streaming rows append to the right block while entries/rows are evicted;
      block state is bounded and cleaned up on task completion/clear/refresh so
      a long-running session cannot accumulate unbounded task metadata.
    - Full-screen blocks are keyed by task id and append-only: `taskStarted`
      opens `┌ task ... start`; `taskLog` rows are indented with `stdout`/
      `stderr` tokens; artifacts/diagnostics use indented `├` rows;
      `taskFinished` closes with `└` summary and short links. Event order is
      never reordered; parallel task blocks remain keyed by task id; no filter/
      search/tab UI is added. Full UTC RFC3339 stays on every line (dim styling
      allowed), `- ` on non-event lines; textual `warning`/`error` tokens,
      no-color semantics and visible release warnings stay intact.
    - UI final status text stays in the footer/status area only; Logs retains
      the CLI `runFinished` line without a duplicate `- ... exited N` row.
  - Tests (automated; exact filters are part of the verification matrix):
    - Update existing: `render_event_line_covers_all_events_and_fallbacks`,
      `render_event_line_sanitizes_every_field`, `draw_color_and_no_color_cells_and_tokens`,
      `lazy_describe_cache_and_error_event`, `drain_caps_per_tick_and_flushes_lines_before_done`,
      `warning_diagnostic_renders_yellow_and_error_red`,
      `run_finished_release_guard_warnings_stay_warning_not_error`,
      `task_log_stderr_stream_and_success_substring_style`,
      `no_color_keeps_textual_severity_and_no_ansi`, `ui_status_lines_use_explicit_records`,
      `timestamp_prefix_renders_utc_full_date`, existing `log_links_*`/`log_link_*`
      tests, PTY `tty_*` tests that assert rendered line tokens, and both
      `example_log_matrix` golden/contract tests.
    - New core/line tests:
      `event_log_inline_links_no_duplicate_targets`,
      `event_log_inline_segments_unique_for_duplicate_text_and_sanitized_values`,
      `event_log_line_mode_no_duplicate_targets_and_one_event_one_line`,
      `event_log_task_block_indentation_is_tui_only`.
    - New TUI block/link tests:
      `task_blocks_indent_output_artifacts_diagnostics_and_close`,
      `task_blocks_parallel_keyed_by_task_id`,
      `task_block_wrap_hit_regions_survive_scroll_resize_and_eviction`,
      `task_block_state_bounded_after_eviction`,
      `task_block_no_color_tokens_and_release_warning_visible`,
      `ui_final_status_not_duplicated_in_logs`,
      `no_color_inline_links_keep_tokens`,
      `inline_links_security_reject_missing_symlink_outside`,
      `inline_links_after_redaction_sanitization_and_long_path_wrap`.
    - New deterministic integration file `crates/polyorch-cli/tests/logging_layout.rs`:
      `log_shape_artifact_task_run_finished_have_no_duplicate_target_labels`,
      `log_shape_line_mode_remains_one_line_per_event_without_block_indent`,
      `log_shape_task_blocks_preserve_event_order_and_parallel_task_ids`,
      `log_shape_inline_links_have_single_hit_region_per_segment`.
    - Matrix invariant added in `example_log_matrix.rs`:
      every rendered line has no duplicate link target/path suffix and every
      structured link appears once per link segment; coverage remains 49 execution +
      23 capability + 7 failure cells; normalized goldens must be intentionally
      refreshed with documented `POLYORCH_UPDATE_LOG_GOLDENS=1` workflow and
      fail on drift.
  - Acceptance criteria (all automated unless marked manual):
    1. All D98 warning/error/no-color/release-warning/link/safe-fs/edit-gate
       tests pass under inline/block grammar and structured segments without
       weakened assertions; `format_record` has no appended duplicate link
       suffix; duplicate/sanitized token tests prove span-based hit regions
       never rely on substring lookup; bounded block-state eviction tests pass.
    2. `cargo test -p polyorch-core --locked event_log`;
       `cargo test -p polyorch-cli --locked --bin polyorch`;
       `cargo test -p polyorch-cli --locked --test logging_layout`;
       `cargo test -p polyorch-cli --locked --test tui_exec`;
       `cargo test -p polyorch-cli --locked --test example_log_matrix` all rc=0.
    3. Matrix coverage guard passes with exact 49/23/7 cells and normalized
       goldens match after explicit refresh; measured matrix time remains <30 s
       in the fast lane and is recorded in evidence.
    4. `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets
       --locked -- -D warnings`, `cargo test --workspace --locked`,
       `bash scripts/check.sh --strict`, and all six
       `scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}`
       lanes pass after F1.
    5. Evidence updated in `docs/governance/logging-contract-evidence.md` with
       F1 commands/results and N41-N44 observed red then restored green; no
       schema/dependency/test weakening and no new `#[ignore]`.
  - Negative proofs: **N41** (reintroduce a duplicate target/path suffix on
    artifact/log/ref lines -> inline/dedupe/golden tests fail), **N42** (drop
    task-block indentation/closing summary or reorder task rows -> block tests
    fail), **N43** (break inline span/hit-region mapping or bypass edit gate/
    safe-fs -> link activation/security tests fail), **N44** (re-add duplicate
    UI final status row -> no-duplicate test fails).

- [x] **F2 — Live `taskLog` streaming for program output**
  - Files (streaming callback forwards raw byte chunks per adjudication #16):
    `crates/polyorch-adapters/src/{lib.rs,process.rs,cargo.rs,cmake.rs,language.rs}`,
    `crates/polyorch-core/src/scheduler.rs` (use existing streaming API; no new
    dependency), `crates/polyorch-cli/src/{run.rs,tui_fullscreen.rs}`, TUI
    line-buffer/task-block tests,
    `crates/polyorch-cli/tests/{tui_exec.rs,example_log_matrix.rs,logging_streaming.rs}`
    (new deterministic CLI live-stream tests),
    `crates/polyorch-adapters/tests/streaming.rs` (new adapter streaming helper
    tests; may share fixtures in `tests/common`),
    `scripts/ci/test-examples-real.sh` (if smoke assertions need live notes),
    docs/evidence/status.
  - Current-code reality (must be wired, not assumed): only `language.rs`
    calls `polyorch_core::scheduler::run_command` (with an empty callback);
    `process.rs`, `cargo.rs` and `cmake.rs` currently use direct
    `Command::output_with_retry` blocking capture. Per adjudication #12, add an
    explicit `BuildAdapter` streaming method (default delegates to `run` so
    existing callers/tests stay compatible) and override it in command adapters
    via one shared helper calling `run_command_streaming`; the streaming callback
    receives raw byte chunks (`FnMut(AdapterStream, &[u8])` shape) and adapters
    only forward them; leave `RunContext` unchanged and add no
    dependency/schema. Per adjudication #13, route every
    external command adapter used by public examples (`cmake`/`cargo`/`process`/
    `python`/`node`/`dotnet`) through the streaming method; QuickJS script tasks
    and pure internal steps keep end-of-task output as an explicit documented
    boundary (future JS streaming may reuse the same sink shape if separately
    ruled). Add tests proving command adapters actually override/emit live, not
    silently fall back to the default.
  - Per adjudication #16, `run.rs` — not adapters — owns per-stream line
    framing, UTF-8 lossy handling, streaming secret redaction
    (`RedactionStream`), bounded line/chunk limits with explicit truncation
    marker, flush/order rules and task id/ref/verb event attribution. It emits
    incremental `taskLog` events with no split lines across events; flushes
    partial lines on EOF/failure/cancel/timeout; preserves full captured
    stdout/stderr for failure diagnostic `detail`, log files and provenance;
    and marks streamed results so `emit_task_logs` does not re-emit duplicate
    chunks. Adapters must not duplicate line framing/truncation/redaction
    policy. Reuse the existing `polyorch_core::scheduler::Stream` type (no
    duplicate adapter stream enum).
  - Explicit streaming pipeline order (must be tested): raw chunk bytes ->
    per-task/per-stream `RedactionStream.push_bytes` (cross-chunk secrets) ->
    UTF-8 lossy line framing/bounded line cap/truncation marker -> completed
    line/chunk `taskLog` event; at EOF/failure/cancel/timeout call
    `finish_bytes()` and flush any retained redaction suffix + partial line
    before `taskFinished`. Log files, failure detail and provenance must contain
    the same redacted content as live events (no secret leak via either path).
    Provider tasks keep their existing `ProviderTaskStream` streaming path;
    script tasks/internal steps keep end-of-task output.
  - TUI event delivery must not drop live events under channel backpressure:
    audit/change `tui_fullscreen.rs` observer/channel handling so `taskLog`
    may be coalesced/bounded while lifecycle and diagnostic events are never
    dropped; add high-volume live tests. Streamed-vs-final bookkeeping must be
    based on whether chunks were actually streamed per task, so zero-output and
    failure-before-output tasks still get their final `taskLog`/diagnostic
    exactly once (no missing and no duplicate events).
  - Determinism contract (adjudication #14): per-stream order is guaranteed;
    live stdout/stderr cross-stream interleaving is arrival-order (may vary)
    and is documented as non-semantic. Normalized goldens canonically group
    each task's live `taskLog` chunks by stream (stdout before stderr, preserving
    within-stream order) and recompute normalized rendered lines/links from that
    canonical event view; runtime assertions separately verify per-stream order,
    no lost/duplicated chunks and stream labels. Lifecycle/artifact/diagnostic/
    run event order remains strict; update the documented golden refresh workflow.
  - TUI appends live rows to the open task block; follow/scroll/bounded buffer/
    parallel task keying stay stable; block closes only after final chunk and
    `taskFinished`.
  - Tests (automated; exact filters are part of the verification matrix):
    - Adapter streaming contract (`crates/polyorch-adapters/tests/streaming.rs`):
      `adapter_run_streaming_overrides_and_default_fallback_contract`
      (dummy legacy adapter proves default delegates to `run`; every real
      command adapter override emits callback chunks before return),
      `adapter_run_streaming_forwards_raw_chunks_without_line_framing`
      (adapters do not split/truncate lines or own event framing),
      `process_adapter_streams_live_stdout_stderr`,
      `cargo_adapter_streams_live_without_changing_outcome`,
      `cmake_adapter_streams_live_without_changing_outcome`,
      `language_adapter_streams_live_for_python_node_dotnet`,
      `streaming_adapter_preserves_failure_detail_and_exit_codes`.
    - CLI live stream (`crates/polyorch-cli/tests/logging_streaming.rs`):
      `cli_live_tasklog_first_chunk_arrives_before_child_exit` (fake tool
      writes first line then blocks on a sentinel file; test reads NDJSON
      incrementally, observes `taskLog` before creating sentinel, then lets the
      tool finish; timeout/kill guard fails closed without sleeps),
      `live_tasklog_preserves_redaction_across_chunk_boundaries`,
      `live_tasklog_redaction_finish_flushes_retained_suffix_at_eof`,
      `live_tasklog_reassembles_lines_and_bounds_truncation`,
      `live_tasklog_failure_preserves_full_detail_and_log_file`,
      `live_tasklog_success_log_files_and_provenance_match_full_output`,
      `live_tasklog_cancel_timeout_flushes_partial_and_orders`,
      `live_tasklog_no_duplicate_final_emission`,
      `live_tasklog_zero_output_and_failure_before_output_no_missing_or_duplicate`,
      `live_tasklog_high_volume_no_event_loss_under_channel_backpressure`,
      `quickjs_script_task_output_stays_end_of_task_and_redacted` (documents
      adjudication #13 boundary and prevents regression),
      `live_tasklog_stdout_stderr_order_contract_and_golden_normalization`
      (runtime per-stream order/no-loss/stream-label assertions plus canonical
      normalized equality for swapped cross-stream chunks).
    - TUI live blocks (`crates/polyorch-cli/tests/tui_exec.rs` and unit tests):
      `tty_live_task_output_appears_in_open_block_before_exit` (sentinel-based
      PTY assertion), `tty_live_blocks_survive_scroll_follow_resize_and_cancel`,
      `tty_live_high_volume_output_stays_responsive`,
      `live_tasklog_buffered_boundary_and_eviction_preserve_follow`.
    - Matrix/PTY adaptation: update `example_log_matrix.rs` normalization to
      canonical per-task/stream live `taskLog` ordering while preserving strict
      lifecycle/artifact/diagnostic/run order; keep stderr canaries for every
      fake command tool; verify every cell's per-stream output concatenation
      equals expected text with no lost/duplicate chunks; refresh normalized
      goldens explicitly; keep 49 assertion cells (49 execution + 23 capability
      + 7 failure) and record measured fast-lane time.
  - Acceptance criteria (all automated unless marked manual):
    1. Adapter streaming tests prove every command adapter override emits
       raw byte chunks before process exit without line framing, legacy
       default delegation works, and failure exit codes/details remain
       unchanged; QuickJS/internal steps are explicitly documented/covered as
       end-of-task boundary.
    2. CLI live tests prove first `taskLog` arrives before child exit,
       per-stream line buffering/reassembly, bounded truncation, streaming
       secret redaction across chunk boundaries including `finish_bytes()` suffix
       flush, partial flush on failure/cancel/timeout, exactly-once emission
       (including zero-output/failure-before-output), and full redacted log
       files/failure detail/provenance preserved.
    2a. High-volume live output tests prove TUI event channel backpressure never
        drops lifecycle/diagnostic events and loses no required task output;
        responsiveness/bounded buffers stay within existing limits.
    3. `cargo test -p polyorch-adapters --locked`;
       `cargo test -p polyorch-cli --locked --test logging_streaming`;
       `cargo test -p polyorch-cli --locked --test example_log_matrix`;
       `cargo test -p polyorch-cli --locked --test tui_exec` all rc=0.
    4. Matrix normalized golden drift is stable across repeated runs with live
       streams; cross-stream swapped chunks normalize identically while
       per-stream changes still fail; coverage remains 49/23/7; measured time
       recorded and <30 s fast-lane budget.
    5. Raw TTY passthrough remains absent; no schema/dependency/`#[ignore]`
       changes; D98 warning/error/no-color/release-warning/link/redaction tests
       stay green.
    6. `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets
       --locked -- -D warnings`, `cargo test --workspace --locked`,
       `bash scripts/check.sh --strict`, all six
       `scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}`
       lanes pass after F2.
    7. `docs/governance/logging-contract-evidence.md` records F1/F2 commands,
       results, measured timings, honest QuickJS/root/real-tool blocked limits,
       and N41-N49 observed red/green; `docs/derived/cli.md` documents live
       output boundary and canonical ordering.
  - Negative proofs: **N45** (disable streaming callback or emit only after
    exit -> live-before-exit test fails), **N46** (skip line buffering or
    cross-chunk redaction -> line/redaction tests fail), **N47** (re-emit full
    output after streaming or drop failure detail -> duplicate/detail tests
    fail), **N48** (make a command adapter silently use the default non-stream
    path or remove per-stream/canonical-order assertions -> streaming contract/
    golden normalization test fails), **N49** (drop lifecycle/diagnostic/task
    events under TUI channel backpressure -> high-volume CLI/PTY test fails).

### Follow-up Verification Matrix

| Slice | Check | Command | Pass criterion |
|---|---|---|---|
| F1 | Core/line log shape | `cargo test -p polyorch-core --locked event_log`; `cargo test -p polyorch-cli --locked --bin polyorch`; `cargo test -p polyorch-cli --locked --test logging_layout` | rc=0; inline-link/no-duplicate/timestamp/tone/no-color tests pass; line mode strict one-event-per-line |
| F1 | TUI blocks + links | `cargo test -p polyorch-cli --locked --bin polyorch`; `cargo test -p polyorch-cli --locked --test tui_exec` | rc=0; block indent/order/parallel/wrap/scroll/resize/edit-gate/security tests pass; release warnings visible |
| F1 | Matrix/goldens | `cargo test -p polyorch-cli --locked --test example_log_matrix` (refresh only via `POLYORCH_UPDATE_LOG_GOLDENS=1 ...`) | rc=0; 49 execution + 23 capability + 7 failure cells; no duplicate targets invariant; measured <30 s |
| F2 | Adapter streaming | `cargo test -p polyorch-adapters --locked` (especially `streaming`, `cargo_adapter`, `cmake_adapter`, `process_adapter`, `language_adapters`) | rc=0; every command adapter override emits live chunks; default delegation/failure details preserved |
| F2 | CLI live taskLog | `cargo test -p polyorch-cli --locked --test logging_streaming` | rc=0; sentinel proves first chunk before exit; line reassembly/redaction(including finish_bytes)/truncation/flush/no-duplicate/zero-output/failure-detail/log-file/provenance assertions pass; high-volume channel backpressure loses no lifecycle/task output; QuickJS boundary test passes |
| F2 | TUI live blocks | `cargo test -p polyorch-cli --locked --test tui_exec` (plus TUI unit tests) | rc=0; live output in open block, scroll/follow/resize/cancel stable; high-volume PTY output stays responsive and loses no required lifecycle/diagnostic rows |
| F2 | Matrix/goldens | `cargo test -p polyorch-cli --locked --test example_log_matrix` | rc=0; canonical per-task/stream golden stable across repeated runs; per-stream normalization assertions; coverage 49/23/7; measured budget recorded |
| F1+F2 | Final gates | `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets --locked -- -D warnings`; `cargo test --workspace --locked`; `bash scripts/check.sh --strict`; `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}` | all rc=0; `check.sh` ok=38 fail=0; six lanes PASS; evidence updated with N41-N49 red/green and honest limits |
| F1+F2 | Real smoke policy | `bash scripts/ci/test-examples-real.sh --self-test`; optional `... all` | self-test rc=0; blocked tools/root legacy still explicit `BLOCKED`, never PASS |

Open items (follow-up): raw TTY passthrough rejected for v1; log
filter/search/tab UI deferred to v2/v3+; QuickJS script tasks and pure internal
steps remain end-of-task (adjudication #13 boundary); F1/F2 are implemented and
locally verified (F1 inline segments/task blocks/security, F2 adapter streaming,
run.rs raw-chunk framing/redaction/limits/flush, TUI bounded channel/no-loss,
per-stream/canonical-golden contract); existing real-smoke/root legacy blocked
limits remain. Parallel precomputed execution (`--jobs > 1`/`--keep-going`)
keeps run-level event emission after scheduled execution and therefore does not
emit live taskLog events during parallel execution; sequential/default external
adapter runs stream live. This follow-up limit is recorded rather than hidden.

## Open Items

- Follow-up F1/F2 (presentation cleanup/task-block layout/inline links and live
  `taskLog` streaming) are implemented locally 2026-12-27; evidence covers D98
  L1-L5 plus F1/F2/N41-N49; no remote push/release claim.
- Implementation landed locally 2026-12-27 with evidence in
  `docs/governance/logging-contract-evidence.md`; no remote push/release claim.
- Timestamp/code-location link extension (3/3) is recorded in the adjudication
  table above; implementation includes timestamp prefix and structured TUI
  links. Compiler code links initially use Cargo/rustc primary spans wired into
  existing failure diagnostic `detail.location`; compiler warning links and
  other adapters without structured output remain plain text until adapter
  output can supply structured locations without new codes/schema/registry
  changes. OSC 8 output, external editor open, and local-time display remain
  deferred. Hermetic `cpp-deps` matrix cells use fake provider profiles with
  temp `tool = "system"`; pinned managed-vcpkg verification remains optional-
  smoke/blocked.
- Log filter/level/grouping UI and CI annotation/external log sinks are
  deferred to v2/v3+; they consume the shared `LogRecord` layer.
- Real `examples/cpp-deps` vcpkg/Conan smoke remains network/tool blocked until
  the environment provides them; root provider actions remain subject to D96
  legacy `.pixi/envs/default` manual handling. Both are recorded `BLOCKED`, not
  passed.
- Fake-tool output fidelity relies on the optional L4 real smoke; any newly
  discovered adapter behavior difference should be added to fake profiles and
  golden tests.
