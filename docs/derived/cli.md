# CLI and Configuration

> **Authoritative for the CLI/configuration product surface** of the next-generation
> replacement (D56-D65). Phases 0a-2b passed locally on branch `next` and the executable
> surface below (including Phase 2b adapters/TUI and Phase 2c local prerequisite/IDE
> scope) is implemented for Linux x64 + Pixi; named platform CI runners remain deferred.
> The frozen v1.0 record's CLI examples remain historical (Phase 1a JS host API
> included); the old CMake
> helper surface lives on the old line, maintenance-only (D61/R1).
> Repository/contributor bootstrap is the separate new-line `bootstrap.sh` (D65), not a
> `polyorch` subcommand; released-binary users need no Rust/C compiler.

## Command Surface (Target v1)

```text
Query:     polyorch graph | list | describe <selector> | plan <selector> | doctor |
           env show <target|env-id> | artifacts | explain <selector> |
           dependents <selector> | schema |
           polyorch ide <query> [selector]
Execution: polyorch configure <target-selector> | build <target-selector> |
           test <target-selector> | pack <target-or-bundle-selector> |
           run <target-or-task-selector> | clean <target-selector> |
           install <target-or-bundle-selector> |
           deploy <target-or-bundle-selector> [--confirm] |
           env install [--locked|--frozen] [env-id...] |
           deps install [--locked|--frozen] [deps-id...] |
           init | fs copy ... | fs link ...
```

Selectors: `target:<id>`, `target:<id>#<verb-or-bound-action>` (standard verbs
configure/build/test/pack/clean/run/install/deploy or a target-bound custom action; bare
target defaults to build), `task:<id>`, `artifact:<target>/<artifact-id>`,
`bundle:<id>#pack|install|deploy`. A bare `<id>` is accepted only when unique across
targets/tasks. `configure/build/test/pack/clean/install/deploy` take target selectors;
`run` executes a target's adapter/action `run` verb or a standalone task; `pack`/`run`/
`install`/`deploy` require a selector. Actions share one prerequisite DAG: adapter
prerequisites (CMake configure -> build -> test/pack/run, pack -> install) and typed
`[actions.*]`/`[targets.<id>.actions.*]` `requires` expand automatically; invoke one
command to run its prerequisites in topological order. Provider env/deps materialization
is a visible prerequisite phase for normal actions; `clean` skips it entirely and only
removes adapter/action-owned build/staging outputs (plan/`--dry-run` previews paths and
sizes; CMake clean removes the managed build directory; Cargo clean safely removes its
adapter-owned target directory without invoking Cargo metadata/clean or requiring provider
PATH; idempotent no-op). `install` materializes the packed artifact into an explicit local
`--prefix`/config prefix without network/publish. `describe` action rows include
optional additive read-only install metadata for the `install` verb (`prefix`,
`installMode: managed|custom`, `destructiveReset`) and TUI Details render the
same prefix/mode/reset summary before Install; existing fields are unchanged.
`clean-staging-root` is a dedicated explicit cleanup operation for known legacy
`dist/install/bindings` layout entries only (current target prefixes and unknown
entries preserved; unknown fails closed): TTY prompts `[y/N]` default No, TUI
`staging.clean` modal defaults to cancel on Enter/N/Esc, non-TTY/`--json`/CI
without `--clear-stale-dist` fails closed with
`POLYORCH_USAGE_STAGING_CLEAN_CONFIRMATION_REQUIRED`, `--dry-run` previews
delete/keep sets, and `--locked`/`--frozen` refuse cleanup; `clean` remains
build-tree-only. Managed CMake and bundle installs
share a transactional lifecycle: the workspace-private ownership ledger under
`.polyorch/state/installs/` records prefix identity, owner target/action, file list and
digests (no hidden marker inside the installed tree); absent/empty destinations install
normally, owned unchanged prefixes replace transactionally and remove stale owned files,
and failures/interruption leave the old prefix intact or recoverable through the
`.polyorch/state/installs/journal/` journal recovered on mutating startup. Non-empty
foreign or modified destinations are never silently overwritten: an interactive terminal
TTY shows the destination and mismatch summary and requires explicit `y`/`yes` (default
No; N/Enter/EOF/Ctrl-C cancels unchanged with non-zero exit), while `--json`, non-TTY,
`CI`, and TUI worker contexts never read stdin and fail closed with
`POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED` hinting `--replace` or a new
`--prefix`. `--replace` bypasses the prompt; full-screen TUI performs a read-only
preflight and uses its existing confirmation modal before spawning the `--json` worker,
passing `--replace` on confirm and spawning no worker on cancel; the worker still
revalidates at install time. Process `[install]` commands and JS actions bound to
install are outside the managed lifecycle (they receive `POLYORCH_INSTALL_PREFIX` only
and own their destination). `clean` stays build-tree-only and never deletes an installed
prefix; v1 has no uninstall/GC command and keeps the `dist/install/<target>` convention.
When neither `--prefix` nor `[targets.<id>.actions.install].prefix` is configured,
`describe` and TUI report `install` disabled with the missing-prefix reason
(unknown/unsupported reasons stay distinct); `deploy` is explicit external
publish/push, requires `--confirm` for execution (TUI asks confirmation), rejects
`--frozen`, uses only config-allowlisted secrets, and `--dry-run` never executes or emits
secret values. `--out-dir` overrides pack output, `--prefix` overrides install prefix,
`--replace` allows managed install replacement of a foreign/modified non-empty prefix,
`--clear-stale-dist` is the explicit non-interactive opt-in for
`clean-staging-root`; `--destination` overrides deploy binding destination, and `run <selector> -- <args...>`
forwards trailing args verbatim (no shell expansion). `plan` accepts target, task, or
bundle selectors; plan data includes `actions` with commands, outputs, notes,
`outputSizes`, and prerequisites. `--dry-run` is the execution-command alias of `plan`
(read-only probes only; never executes or writes; JS actions run only on explicit
execution). Explicit `configure` is an action, not hidden in build/test/pack/run; its CMake
cache fingerprint is keyed by effective environment and stale state is rebuilt. `why` is
not a v1 command (removed, no alias; unknown command exits 2); `explain`/`dependents`
cover graph/dependency/planning/blocking/reverse graph, not cache misses.

Workspace discovery searches upward for `polyorch.toml` unless `--manifest <path>` (the
path to `polyorch.toml`) is given. Flags: `--json`, `--locked`, `--frozen` (mutually
exclusive; frozen implies locked), `--platform <canonical-id>` (single slice; default
host), `--env <binding-id>` (override declared `[env.*]` binding for the invocation; unknown ids exit 2; affects target/task/doctor/TUI display and active provider materialization/frozen checks while `polyorch.lock` still records all declared env providers), `--toolchain <env-binding-id>` (override `defaults.toolchain` and every `deps.<id>.toolchain` for one invocation; unknown ids exit 2 with `POLYORCH_CONFIG_UNKNOWN_ENV_BINDING`; composes with `--env`), `--dry-run`, `--plain` (TUI line-mode fallback), `--no-mouse` (TUI-only: disable mouse capture; no-op for CLI/line output), `--no-color` (TUI-only no-op for CLI/line output; also disabled by non-empty `NO_COLOR`), `--verbose` (log level/path
documented), dev override `--source <path>` / `POLYORCH_DEV_SOURCE`. `--no-mouse` and
`--no-color` are never forwarded to child processes. Parallel resource flags (D101):
`--jobs <auto|1..=256>` is the whole-run CPU job budget (default `auto` =
`max(1, floor(effective_cpus*2/3))`; `POLYORCH_JOBS` environment override below CLI),
`--workers <auto|1..=jobs>` caps concurrently active outer wrappers (default `auto` =
jobs; `POLYORCH_WORKERS`), and `--keep-going` continues independent tasks after a failure
while skipping failed/skipped dependents (fail-fast default). Precedence is CLI > env >
`[parallel]` in `polyorch.toml` > auto; changing `[parallel]` does not stale
`polyorch.lock` (execution policy excluded from resolution digest). `plan --json` includes
deterministic `parallel` policy/source only; `runStarted`/provenance include resolved
jobs/workers/effectiveCpus/memoryGuard observations. Non-cooperative/unknown-output
targets remain exclusive/fixed; CMake/Cargo jobserver actions share FIFO tokens
(`jobs - workers`, accounting for client implicit slots) and never receive explicit
per-child parallel levels under shared FIFO. `--jobs 1` is sequential fixed 1.
`--event-schema-version` remains phase-marked and rejected until its Phase 2/3
negotiation contract is implemented. TUI shows compact `P:<jobs>/<workers> <source>` in
the header and full parallel details in Details; Action Palette `Parallel settings`
(Ctrl-P search, no new shortcut) opens a session-only prompt (Tab switch, Enter apply,
Ctrl-U clear field, Ctrl-R reset inherited, Esc cancel) that never writes
`polyorch.toml`.

Explicit schema migration scaffold (Phase 2a-2): `polyorch migrate [--from N] [--to N]`
uses the version dispatch table exposed in `schema --json` (`versionTable.migrations`);
v1 has no registered migrations, so every invocation returns query-envelope refusal
`POLYORCH_CONFIG_MIGRATION_UNSUPPORTED` (exit 2, `data: null`) and never edits files or
auto-migrates configs. Unknown/no-op/from-target pairs are refused the same way.

Additive CI exporters (Phase 2a-2): `--diagnostics-format sarif` writes
`.polyorch/runs/<run-id>/diagnostics.sarif` (SARIF 2.1.0; diagnostic codes as rules,
severity error/warning/note mapping, message/help/target/task/related/detail in result
properties) and `--test-report junit` writes `.polyorch/runs/<run-id>/test-report.xml`
(testsuite per run with testcase per task; failed task -> `<failure>`, skipped ->
`<skipped>`, cancelled/timed_out -> `<error>`). Both are additive artifacts from stable
schemas; unknown fields are tolerated by readers, no schema fork is introduced, and
NDJSON events remain the canonical machine stream. Unsupported format values fail
before execution with `POLYORCH_USAGE_INVALID_ARGUMENT`.

Machine output: query commands and leaf `fs` with `--json` always emit one JSON document
`{schemaVersion, command, data, diagnostics}` (even on failure: `data: null` + diagnostics
+ matching exit code). Execution commands with `--json` always emit NDJSON ending in
`runFinished` (pre-run validation/config/lock failures emit no task events but a terminal
`runFinished` with diagnostics/exitCode). Event types (`runStarted`, `taskStarted`,
`taskLog`, `taskDiagnostic`, `taskArtifact`, `taskFinished`, `runFinished`) carry fixed
payload fields/status enums from `events.schema.json`; stdout is reserved for structured
output/events; full logs/events/provenance write to private `.polyorch/runs/<run-id>/`
(0700 dirs, 0600 files); TUI event delivery uses the bounded channel with backpressure so
lifecycle/diagnostic events are never dropped and live `taskLog` chunks are not silently
lost; input line framing is bounded at 64 KiB with an explicit `<truncated>` marker.
Messages/help text are editable; diagnostic `code` is immutable.

**Human log projection (D98):** presentation derives from structured events, never text
substrings: diagnostic `severity` maps `error` to red, `warning` to yellow, `note`/`help`
to default; `taskLog` `stderr` uses the warning/stream style while `stdout` stays
default; lifecycle success (`taskFinished`/`runFinished` `success`/`success_with_skips`)
is green and failed/cancelled/timed-out states red; release-guard warnings remain visible
as warnings and are never suppressed. `--no-color`/`NO_COLOR`/non-TTY never emit
foreground colors but keep textual `warning`/`error` tokens and bold error/success
styling; child text containing `success`/`failed` does not change classification. Every
human log line begins with the full UTC RFC3339 timestamp copied verbatim from the event
envelope (`2026-12-27T12:27:15Z`), never render-time/local time; non-event UI/status lines
and malformed-event fallbacks use `- `. The shared `polyorch_core::event_log` projection
also produces trusted `LogLink` metadata (`ref`, artifact, log, run, provenance, and code
locations from existing free-form `diagnostic.detail.location` with workspace-relative
`path`, 1-based `line`/`column`, optional `endLine`/`endColumn`). Code locations are
populated from real adapter spans (Cargo/rustc primary span first, wired into the
existing adapter failure diagnostic `detail.location`); compiler warnings and adapters
without structured spans remain plain text, no schema/diagnostic-registry fields change,
and untrusted child ESC/OSC text is sanitized and never becomes a link (OSC 8 output and
external-editor opening remain deferred).

**Inline links, task blocks, and live output (D98 F1/F2):** `LogRecord` stores structured
`LogSegment` spans (`text` + optional `LogLink`), so inline trusted links are the token
text itself and `format_record` joins timestamp + segments with no tail-appended
duplicate target/path suffix. Line mode stays one event per line: task/action refs
collapse to one compact token (for example `cpp#build`), `taskLog` prints
`log <task> <stream>: <line>` without repeating `ref`/`verb`, `taskArtifact` prints the
artifact id once as its clickable token, `taskFinished` uses short log markers
(`↗ stdout`/`↗ stderr`), and `runFinished` uses inline clickable `runDir`/`provenance`
tokens (invalid/missing values stay sanitized `runDir=<value>` / `-`). The full-screen
TUI renders task blocks keyed by task id over the same records (`┌` start, `│` stream
rows, `├─` artifact/diagnostic rows, `└` close summary) with bounded open-block state
cleared on completion/clear/eviction; UI final status stays in the footer/status area
only and never duplicates as a Logs row. External command adapters stream live output
through `BuildAdapter::run_streaming` (default delegates to `run`; process/cargo/cmake/
python/node/dotnet override it with a raw-byte chunk callback); `run.rs` owns per-task/
per-stream `RedactionStream` chunk redaction, UTF-8 lossy line reassembly, the 64 KiB line
bound/truncation marker, EOF/failure/cancel/timeout finish+partial flush before
`taskFinished`, and exactly-once emission (streamed results skip final re-emission;
zero-output/failure-before-output still emit final status exactly once). Log files,
failure diagnostic detail, and provenance carry the same redacted streamed content;
QuickJS script tasks and pure internal steps remain end-of-task (no raw TTY passthrough).
Cross-stream stdout/stderr arrival order is non-semantic: normalized goldens canonically
group each task's live `taskLog` chunks by stream (stdout before stderr, preserving
within-stream order), while runtime checks assert per-stream order, stream labels, no
loss, and no duplicates.

**Exit/status matrix:** `0` success (partial SKIP after at least one executed task still
`0` with `success_with_skips`); `1` build/test/task failure, timeout, cancellation,
internal panic mapped with INTERNAL diagnostic (Phase 2 `--keep-going` any failure); `2` usage/
config/schema/lock/frozen/tool-missing/platform prerequisite unmet/invalid plugin;
`3` valid canonical platform/target unsupported by current PolyOrch capability with no
task executed. Unknown platform id = 2; `runFinished.exitCode` matches process exit;
failure/validation beats skip.

Client surface starts with the CLI/JSON/events contracts and adds thin Phase 2 adapters.
Phase 2a-2 adds a thin MCP stdio server adapter: `polyorch mcp [--manifest <path>]`
speaks newline-delimited JSON-RPC 2.0 on stdio (`initialize`, `notifications/initialized`,
`ping`, `tools/list`, `tools/call`; protocolVersion `2026-07-28`), exposes read-only
query tools mapping onto stable JSON query envelopes (`polyorch_schema`, `_list`,
`_graph`, `_plan`, `_describe`, `_doctor`, `_artifacts`, `_explain`, `_dependents`),
rejects batches/malformed requests with standard JSON-RPC errors, and never spawns
subprocesses or reads credentials. It is not a duplicate execution engine and does not
expose build/test execution in this phase.

Phase 2b adds the TUI `polyorch tui` (D78, extended by D80/D81 and by the D86/D87
IDE layout to a full-screen interactive thin frontend over the existing query and CLI
execution engine). On an interactive TTY when execution gates pass, `polyorch tui` (and
`./polyorch.sh tui`, whose static `-h` help remains side-effect-free) starts a full-screen
`ratatui 0.29`/`crossterm 0.28.1` alternate-screen UI: header counts (`targets: N
tasks: M  envs: K`) and `execution: enabled`, a responsive shell, status/hints footer,
and a right-aligned mouse state label (`mouse:on`, `mouse:off (--no-mouse)`,
`mouse:unavailable (keys)`). At width >= 100 and body height >= 18 the IDE layout shows
Workspace (top-left) and Files (bottom-left) in the sidebar, Main (context Details, file
preview, or editor) on the right, and Logs below Main; narrower terminals fall back to
Compact, Stacked, or Single layouts with four focusable views (Workspace, Files,
Main, Logs); focused Files renders full body and the footer exposes a Files/Back
toggle. The status row shows
`ready focus:<Pane>` plus `edit:<on|off>  all:<on|off>  zoom:<Pane|none>` (compact
`e:/a:/z:` suffix below width 60). Workspace Outline unifies `Targets (N)`, `Tasks (M)`,
`Environments (N)`, `Dependencies (N)`, and `Execution (N)` nodes; expanded target nodes
show a default-collapsed Actions group (Configure/Build/Test/Pack/Run/Clean/Install/
Deploy plus bound custom actions) plus `Needs` and direct `Used by` references (direct
graph edges, not the CLI transitive `dependents` query); tasks show `Needs`/`Used by`;
config nodes are leaf rows (active env rows carry `[active]`, empty sections show an
inert `-` row). Unsupported actions stay listed in `Actions` as `(disabled: <reason>)`
and report `action disabled: <reason>` when selected, clicked, focused in the action
bar, or invoked via Palette/footer/shortcut; unknown target capability disables target
actions with a retryable reason; contextual footer hints list only enabled applicable
actions. `describe` reports supported `verbs` plus an `actions` array with
enabled/reason/prerequisites and declared custom actions. Workspace keys: `j/k`/arrows select, `PgUp`/`PgDn`/`Home`/`End` navigate,
`Enter`/`Space` expand/collapse or jump, and run a selected action row; `Right`/`Left`
expand/collapse sections, targets, `Actions`, and references; `/` filters
id/selector/kind/provider, `F5`/`Ctrl-R` refresh atomically. Selecting an action row
keeps the parent target Details visible and highlights the matching Details action-bar
button; Enter or mouse click executes the parent `target:<id>` with verb `<verb>` (Clean
keeps its confirmation).
Files keys: `j/k` select, `Enter`/`Space` toggle directories or open a file preview in
Main, `Right`/`Left` expand/collapse, `n` new file draft, `N` new folder, `F2` rename,
`Delete` delete with confirmation, `e` edit, `a` Show all, `/` files filter. Main keys:
`j/k`/`PgUp`/`PgDn`/`Home`/`End` scroll, `w` wrap preview, `e` edit previewed file; in
Details `Left`/`Right` move keyboard focus across the action bar buttons, `Enter`
activates the focused button, and `Esc` clears button focus before normal Main-Esc
returns to the last navigator (else clears filter/status). Logs keys: `j/k`/`PgUp`/`PgDn`/
`Home`/`End` scroll, `f` follow, `w` wrap, `l` clear in-memory logs, `g`/`G` top/bottom,
`n`/`p` move link focus across structured log links, `Enter` activates the focused link
(or focused Logs action button), mouse click activates a clicked link, `Left`/`Right`
focus the Logs action buttons and `Enter` activates the focused button (`Esc` clears
link/button focus before normal Logs-Esc), `x` cancels running execution. Link targets:
`ref` selects the Workspace target/action, artifact/log/run/provenance open a read-only
Main preview (run directories list their entries), and code links open a validated
workspace-relative file preview scrolled/clamped to `line:column`; missing, symlinked or
escaping targets report a status error without following outside the workspace, and
editing still requires the explicit `Ctrl-E` gate. Tool panes collapse
to a one-line clickable stub when expanded; clicking pane title buttons or collapsed
stubs also folds/expands or zooms, and collapsing both Workspace and Files leaves a
one-column W/F rail to restore them; Main is never collapsed and only supports zoom.
Global keys:
`Tab`/`BackTab` cycle visible panes, `z` toggles pane zoom, `h` folds or expands the
focused tool pane, `Enter`/`Space` expands a focused collapsed stub, `Ctrl-E` toggle the
edit gate (default off), `C`/`b`/`t`/`p`/`r`/`c`/`i`/`D` execute only from Workspace focus or Main Details (task supports
run only (r); read-only config nodes reject target verbs), `i`/`v` run dependency
install/verify when a Dependencies node is selected, `x`/Ctrl-C cancel/reap, `q` quits via the
unsaved guard, `Ctrl-Z` suspends outside Edit, `?` opens the scrollable `Keybindings`
help overlay, and `:`/`Ctrl-P` opens the context-aware Action Palette. Edit mode owns printable text,
`Enter`, `Tab` (two spaces), navigation keys, `Ctrl-S` save, `Ctrl-Z`/`Ctrl-Y` undo/redo,
and `Esc` exit (unsaved guard); other control/function keys are ignored. The footer shows
contextual action hints per focus (action name then key, e.g. `Build b`, `Test t`,
`Actions Ctrl-P`), with compact width tokens and another pager-friendly `?` overlay;
underlined footer action hints are clickable when mouse is active and disabled
config/selection/edit-gate rules report the same reason as keyboard and palette.
Target/task Details show `selector`, `kind`, `adapter`, `needs`, direct `dependents`,
effective `platforms`/`platformSet` and resolved `env`/`exec`/`deps` (values inherited
from `[defaults]`, including platforms resolved from `defaults.platform_set`, carry a
`(default)` marker; explicit target/task values and `--env` overrides do not), and doctor
`tool`/`tool hint` fields and the effective `deps toolchain`; config-node Details show
`status`, `provider`, `manifest`, `lockfile`, `environment`, `prefix`, `active`, and
`hint` from read-only doctor checks (absent optional fields `-`) with display-width
wrapping and scrolling. Dependencies Details additionally show `toolchain` (with
`(override)` when `--toolchain` or the TUI session override changed it), `tool source`,
`tool`, `tool version`,
`vcpkg root`/`conan home` where applicable, and `hint`; Environment Details show
`used by deps` when referenced by dependency toolchains and expose session `Activate`/
`Reset` actions. Target Details show the complete Details action bar (`[Configure C]`, `[Build b]`,
`[Test t]`, `[Pack p]`, `[Run r]`, `[Clean c]`, `[Install i]`, `[Deploy D]`; compact
`[C] [b] [t] [p] [r] [c] [i] [D]` wraps into rows in narrow panes); task Details show
`[Run r]`; Environment
Details show `[Activate a]` and, when a session override exists, `[Reset d]`;
Dependencies Details show `[Install i]` (`polyorch deps install <id>`) and
`[Verify v]` (frozen verify path); other read-only config nodes show none;
while an execution runs they remain disabled and `[Cancel x]` is enabled; narrow panes
fall back to compact shortcut buttons (`[C] [b] [t] [p] [r] [c] [i] [D]` or `[i] [v]`).
Clicking a button focuses Main and runs the same enablement/dispatch path as keys and
palette (disabled buttons report `action disabled: <reason>`; Clean and Deploy keep
their confirmations). Logs show a fixed Logs action bar
(`[Clear l]`, `[Follow f]`, `[Wrap w]`, `[Top g]`, `[Bottom G]`; compact
`[l] [f] [w] [g] [G]` in narrow panes) using the same mouse/Left-Right/Enter/Esc path;
Clear is view-only (it empties the in-memory log buffer and resets follow/scroll but
never deletes `.polyorch/runs` artifacts) and is disabled with
`action disabled: no logs to clear` when empty; Top/Bottom are disabled with
`action disabled: no logs` when empty. The full-screen UI
also clones safe flags with `no_subprocess_probes` so read-only queries never launch tool
version probes; the line-mode `list` adds `deps`/`exec` fields alongside `envs`, and
`describe` reports effective `platforms`/`platformSet`, resolved bindings, a
`defaulted` field-name list so inherited values can be marked `(default)`, and for
targets the supported `verbs` list (process uses per-verb manifest tables; other
built-in adapters use their capability card).

In Orca terminals (all six markers: `ORCA_TERMINAL_HANDLE`, `ORCA_PANE_KEY`,
`ORCA_APP_VERSION`, `ORCA_VERSION`, `ORCA_USER_DATA`, `ORCA_WORKSPACE_ID`;
empty-value presence counts), file-row labels and Preview and Edit titles carry a
leading blank braille-cell guard U+2800 as a one-cell blank whose layout accounts
for that cell, so Orca's file-tap detector routes clicks to the TUI mouse protocol
instead of showing its host file-link popup. Mouse is enabled by default with SGR capture and every action has a keyboard equivalent:
click rows/panes/expander glyphs (clicking a Files directory row toggles expand/collapse; double-clicking a file row opens its preview in Main and never launches external tools; clicking a target `Actions` group toggles it and clicking an action row runs its verb),
pane title fold/zoom buttons, collapsed stubs and the W/F sidebar rail, reference
jump, Details and Logs action buttons, wheel hovered panes, scrollbar thumb drag/track click on overflowing panes, and
clickable underlined footer action hints plus
the `Actions` entry. `--no-mouse` disables capture for
keyboard-only use and terminal copy-paste/clipboard selection (mouse capture intercepts
terminal selection; use `--no-mouse` or the terminal bypass modifier such as Shift/Option
for copy-paste); scrollbar position indicators remain visible. `--no-color` or a
non-empty `NO_COLOR` disables colors while keeping semantic text tokens and bold
error/success styling. The lightweight Action Palette opens with `Ctrl-P` or `:`,
orders current-selection actions first (target actions, task Run, read-only config
actions like refresh/filter/help, or Cancel while running), filters title/id/shortcut,
selects with Up/Down (including disabled rows with reasons), runs with Enter, closes with
Esc/`Ctrl-P`, has no quit action, and requires a two-step confirmation for destructive
clean; it never accepts arbitrary shell or parameters.
The Files browser and editor cover protected state directories and use only the core strict `FsRoot` primitives (no
`std::fs` writes): symlinks are inert/rejected, non-UTF-8 names render escaped and inert,
default-visible dot directories such as `.pixi`/`.polyorch`/`.git` are shown in Files by default;
protected state directories `.git`/`.polyorch`/`.pixi` are view-only even with Show all and edit enabled (target,
ancestors, and recursive descendants checked), and `--dry-run`/`--frozen` lock editing
off while default/`--locked` allow the explicit gate. `[ro]` marks protected and
no-write-bit files; edit attempts report `protected state directory is read-only` or
`file is read-only`, and main.edit stats the current path reporting `cannot check file:`
or `file is not a regular file`; new-file prompts reject duplicates with
`file already exists`. Edits stay memory-only until
`Ctrl-S`; new files exist only as drafts until exclusive first save (`0644`), existing
files preserve LF/CRLF and final newline plus mode `& 0o777` (special bits stripped),
binary/non-UTF-8/oversized/mixed-EOL files are not editable, previews truncate safely,
and saves compare original bytes first and refuse on external change/delete (a
concurrent-writer window between check and replace is a documented boundary, not OS CAS).
Saves use core `WriteOutcome` states reported as `saved <rel>`,
`saved <rel> (durability best-effort)` (parent fsync unsupported), or
`saved <rel> (durability unconfirmed)` (parent fsync error, committed file kept).
Unsaved modal keys are `s/Enter save`, `d discard`, and `Esc cancel`.
Preview/edit content is sanitized before display and never written to logs/status/events
or provenance; layout/edit gate state is memory-only with no schema changes. Deferred:
copy/move/paste, delete undo/trash, multi-file tabs, syntax highlighting/formatting,
search-replace, external editor, digit pane jumps, drag-resize/persisted layout, and
arbitrary binary creation.

`polyorch tui` also accepts an optional positional manifest path as shorthand for
`--manifest`: a `polyorch.toml` file or a workspace directory containing it, relative to
the invocation working directory or absolute (`./polyorch.sh tui examples/tutorial`).
Passing both a positional path and `--manifest`, or more than one positional path, is a
usage error. Usage and help are documented in the UI footer, Help overlay, and
`./polyorch.sh tui -h`.

The UI is thin: it renders `query_data` results, lazily describes selected nodes, spawns
the current `polyorch` executable through the existing engine/scheduler with `--json`
and forwarded mode flags (never `--plain`/`--no-mouse`/`--no-color` or `--dry-run`),
never reads task, provider, or plugin credentials, keeps selected local file contents
memory-only (not recorded), and never duplicates scheduler/redaction logic. Execution runs in
a background worker over a bounded 256-item channel; `EventWriter` flushes lines before
`Done`, logs are capped (5000 lines/8 MiB) with display-width wrapping/follow cache,
and cancellation uses a pending latch (`0s SIGINT -> 1s SIGTERM -> 2s SIGKILL -> 5s
force restore+exit 1`) with a post-exit group sweep so same-group SIGINT-ignoring children
cannot orphan. Full-screen owns SIGINT/SIGTERM/SIGHUP/SIGTSTP as the single handler and
forwards to the active child group via the async-signal-safe `StreamSignalMode::External`
seam; external idle signals restore and exit 1, active signals cancel/reap/restore and
exit 1. Terminal raw/alternate/cursor/mouse state is an explicit RAII `TerminalSession`
with partial-init rollback, mouse-capture failure fallback to keyboard-only, ordered
restore (`?1006l`/`?1015l`/`?1002l`/`?1000l` then cursor/alt), thread-aware panic hook
restore, and cleanup on draw errors/every exit; controlled suspend uses `SIGSTOP` and
refuses while an execution is running. The child resets default signal handling and sets
Linux parent-death cleanup, and readers use bounded `poll`/stop-flag drain (with a
documented `shortcut:` for setsid-escaped descendants). Secret redaction remains owned
by the child CLI engine; the TUI displays the redacted event stream.

Without a TTY, or when execution is disabled, or with `--plain`, `polyorch tui` keeps the
line-oriented snapshot/REPL (full-screen-only features such as mouse, outline expansion,
references, task execution via `r`, filter, palette, scrollbars, and suspend/resume stay
absent from line mode): it renders `schema`, target/task/env counts, a `Targets (N)`
dependency tree (roots are targets without resolvable target `needs`; dependents nest
with `├─`/`└─`/`│  ` prefixes and unresolved/non-target needs stay visible as
`needs=...`), and `targets (N): ...`/`tasks (M): ...`/`envs (K): ...` list lines; absent
list values render `-`. Line mode accepts `schema`, `list`, `graph`, `plan <selector>`,
`describe <selector>`, `doctor`, `artifacts`, `explain <selector>`,
`dependents <selector>`, `help`, and `quit`/`q`/`exit`, delegating each read-only view to
the same stable JSON query contracts as the CLI/MCP (`query_data`) and disabling doctor
subprocess probes. Line execution commands are `build|test|pack|clean
<target-selector>` and `run <target-or-task-selector>` (selectors must be non-empty, start
without `-`, contain no whitespace/extra token and no control characters).

Execution gating precedence is `dry-run` -> `CI` -> `TERM unavailable or dumb` ->
`non-TTY`: dashboard/help prints `execution: enabled` or `execution: disabled (<reason>)`,
and disabled commands print `error <verb>: execution disabled (<reason>)` with no task
execution or workspace writes. The streaming runner drains child stdout/stderr
concurrently through bounded `poll` readers and a bounded channel with a 64 KiB raw-line
cap (`<truncated>` marker), renders canonical NDJSON events line-by-line (`run start ...`,
`task ...`, `log ...`, `diagnostic ...`, `artifact ...`, `run ...`), and prefixes child
stderr lines with `stderr:`. All rendered strings pass one terminal sanitizer (CR, ESC,
C0/C1 controls, bidi/format controls including U+061C/U+200B..U+200F/U+2028/U+2029/
U+FEFF/Unicode tags; tabs preserved); unknown/malformed/wrong-typed events fall back to
sanitized `event: <raw>`. The parent drains and reaps without orphans, reports stable
`cannot start polyorch child`, `wait failed`, or missing-`runFinished` fallback errors,
and keeps the TUI usable with `q`/`quit` exiting 0 even after failed or cancelled
execution. Full-screen tests cover navigation/help/resize, execution success/failure,
cancellation/escalation, secret canaries, unsafe bytes, external signals, worker/UI
panics, draw failures, and terminal/termios restoration; `--plain` and disabled paths
never enter the alternate screen and never write workspace state.

Phase 2c adds the IDE thin CLI/JSON adapter `polyorch ide <query> [selector]` over the
same read-only query commands (`schema/list/graph/plan/describe/doctor/artifacts/explain/
dependents`): it always emits one stable query JSON envelope, rejects execution commands
and extra arguments, has no LSP/DAP server or duplicate engine, reads no credentials, and
disables doctor subprocess probes. Client ordering is MCP (Phase 2a-2) -> TUI (Phase 2b)
-> IDE (Phase 2c); Web is deferred (future loopback read-only serve + token for writes);
no LSP/debugger/full Docker UI. MCP and IDE remain read-only clients that never own
subprocesses or credentials; the TUI thin frontend launches only the current `polyorch`
executable through the existing CLI engine, never reads task, provider, or plugin
credentials, keeps selected local file contents memory-only (not recorded), and does not
duplicate the scheduler or redaction.

## Run Logs, Events, and Provenance Paths

Execution, `env install`, and `deps install` runs use `.polyorch/runs/<run-id>/` (private
dirs 0700, files 0600), where `<run-id>` is reported in `runStarted`/`runFinished` and
exposed via `runDir`/`provenancePath` fields:

- `.polyorch/runs/<run-id>/events.ndjson` — full NDJSON event history (including task
  log/diagnostic/artifact events; stdout forwarding may coalesce only `taskLog` under
  backpressure, lifecycle/diagnostic events are never dropped);
- `.polyorch/runs/<run-id>/provenance.json` — origin marker/guards/secrets names only/
  artifacts/timestamps; produced workspace-relative ELF artifacts are inspected before
  import and carry ELF-derived `prerequisites` in `taskArtifact` events and provenance
  artifact records (incompatible/malformed ELF fails with stable PLATFORM diagnostics);
- `.polyorch/runs/<run-id>/logs/<safe-task-id>.stdout.log` and `.stderr.log` — per-task
  logs (paths also emitted in `taskFinished.logPaths`). Failed prerequisites emit explicit
  `taskFinished` `status="skipped"` plus `POLYORCH_TASK_SKIPPED` diagnostic events
  carrying `ref`/`verb` and the failed dependency reason for downstream nodes; TUI
  reduces per-action state from those structured events and uses only pre-task/start
  fallback state when no root `taskFinished` arrived.

v1 does not automatically prune old run directories; delete old
`.polyorch/runs/<run-id>/` directories manually if disk cleanup is needed.
Provider materialization (`env-<id>`/`deps-<id>` tasks) runs after `runStarted`; provider
and external command adapter output is streamed line-by-line as `taskLog` events and
redacted captured logs are written under `.polyorch/runs/<run-id>/logs/` for
build/test/run and `deps install`; QuickJS script tasks and internal steps remain
end-of-task. Read-only `plan`/dry-run never executes configure and raw TTY passthrough
is rejected in v1.

**Log contract matrix (D98):** `cargo test -p polyorch-cli --locked --test
example_log_matrix` derives cells from `examples/*/polyorch.toml` plus root
`polyorch.toml` and `describe` actions, executes every enabled tutorial/dependencies/root
`target:self` cell against hermetic fake tools (stdout NDJSON-only; lifecycle/attribution/
diagnostic/projection/log-file/cleanup/owner invariants; normalized rendered lines and
links), checks disabled capability rows report truthful reasons without execution, and
keeps failure/skip fixtures (`POLYORCH_TASK_SKIPPED` warning and downstream skipped
`ref`/`verb`). Normalized goldens live under `tests/golden/log-contract/*.json`
(`tutorial`, `dependencies`, `root`, `failures`); refresh explicitly with
`POLYORCH_UPDATE_LOG_GOLDENS=1 cargo test -p polyorch-cli --locked --test
example_log_matrix` (no auto-write in CI) and the coverage guard fails on unexecuted or
stale cells. The matrix also asserts each rendered line is timestamp + structured segments
only (no legacy duplicate target/path suffix), each link owns exactly one segment, and each
task's per-stream live `taskLog` concatenation matches its redacted log file; normalized
goldens canonicalize each task's live stream chunks by stream (stdout before stderr,
within-stream order preserved) and renumber normalized `seq` deterministically. `dependencies`
provider cells use fake `vcpkg`/`conan` profiles with the temp
copy configured as `tool = "system"` (hermetic; real managed-vcpkg pin verification is an
honest optional-smoke/blocked limit). Optional real-tool smoke:
`bash scripts/ci/test-examples-real.sh [tutorial|dependencies|self|all] [--require-all]
[--self-test]` reports per-cell `PASS`/`FAIL`/`BLOCKED`, exits nonzero on `FAIL`
(`--require-all` also on `BLOCKED`), and its self-test asserts a missing tool is
`BLOCKED`, never `PASS`; missing tools, managed-vcpkg absence and root legacy
`.pixi/envs/default` state are recorded as `BLOCKED`, never passed. Execution
materializes only dependency bindings referenced by active plan nodes and their
toolchain envs; `deps install` without ids prewarms all `[deps.*]`, while explicit ids
scope both deps and toolchain envs. Dependency state is scoped by
`<binding-id>/<toolchain-id>` under `.polyorch/deps`, `.polyorch/conan-home`, and
`.polyorch/cache/vcpkg`, with local-only fingerprints in `.polyorch/local-state.json`;
managed install ownership ledgers and journals live under `.polyorch/state/installs/`
(0600 files under private 0700 directories, covered by read-only `doctor` state checks);
`--locked` rebuilds stale state with backup/atomic replacement while preserving the lock
and old state on failure. Generated local state (`.polyorch/deps`,
`.polyorch/conan-home`, `.polyorch/cache`, `.polyorch/env-activation`) is regenerable;
stop active runs before manual cleanup (v1 has no `deps clean`/GC command).
> **D96 local-state hardening (implemented 2026-12-25):** fresh dependency/env
> state reuses ownership/completion markers under `.polyorch/state/` plus
> required outputs without invoking provider tools; stale rebuilds use a journaled
> backup/restore transaction under `.polyorch/.tmp/` with mutating-startup
> recovery; activation fingerprints cover only the selected env record; all
> PolyOrch-owned state paths are symlink-confined with private permissions;
> markerless legacy state is refused untouched (`POLYORCH_LOCAL_STATE_UNRECOGNIZED`);
> system-toolchain vcpkg caches stay workspace-local; `doctor` adds read-only
> `state-*`/`runs-usage` checks; `init` writes `/.polyorch/` to `.gitignore` only
> when absent. v1 still has no clean/GC command; see
> [`../governance/local-state-architecture-evidence.md`](../governance/local-state-architecture-evidence.md).
`doctor` reports config/version/lock/env/exec/target checks with actionable hints; deps
checks add `toolchain`, `toolchainProvider`, `toolSource`, `toolVersion`, `tool`,
`toolPath` (local diagnostic), `vcpkgRoot`, `conanHome`, and toolchain/tool/root/home
hints without writing workspace state. `polyorch deps install [--locked|--frozen]
[deps-id...]` prewarms selected toolchain envs and dependency providers (all deps when no
ids; unknown ids exit 2), emits `deps-install` NDJSON/provenance events with env and deps
task ids, auto-ensures managed vcpkg only in default mode, initializes workspace-local
Conan homes/profiles, verifies only under `--frozen`, and composes with `--env` and
`--toolchain`.

## `polyorch.toml` Schema v1 (Draft, closed per D64 #4)

Top-level tables: `[workspace]`, `[defaults]`, `[targets.<id>]`, `[env.<id>]`,
`[deps.<id>]`, `[exec.<id>]`, `[platform_sets.<id>]`, `[tasks.<id>]`, `[plugins.<id>]`,
`[actions.<id>]`, `[targets.<id>.actions.<verb>]`, and `[bundles.<id>]`. Unknown keys,
absolute/escaping paths, build flags/dependency versions/commands outside allowed task/
process descriptors, multiple primary adapters, duplicate ids, unknown refs, duplicate
normalized edges, cycles, ambiguous bare ids, and free-form metadata fail validation
with stable diagnostics. `[actions.<id>]` are closed JS action declarations
(`runtime = "js"`, workspace-relative `script`, explicit `permissions` such as
`process`, inputs/outputs/requires/env/pass_env/secrets/timeout/limits); target action
bindings may reference an action and set typed pack `out_dir`, install `prefix`, deploy
`destination`, default `args`, env/pass_env/secrets/timeout, and `requires`. The public
tutorial C++ target includes a demo `[targets.cpp.actions.install]` prefix binding;
`clean` and `--dry-run`/plan remain read-only previews.
`[bundles.<id>]` declares typed members (`target`, optional `slot`/`dest`), layout
`merged|isolated|auto`, and optional `out_dir`; mixed pixi/system members are allowed
and recorded as external in the bundle manifest. Unknown/cyclic/conflicting action and
bundle configuration fails validation.

Rules (D64 #1-#5/#12):

- Static TOML only; `[platform_sets.<id>] platforms = [...]` is a named canonical-platform
  list referenced via `platform_set = "<id>"` (or inline `platforms = [...]`); no
  `[workspace] members`, singular `[target.*]`, untyped mixed `deps`, target outputs,
  free-form `metadata`, provider fallback lists, or condition/variable interpolation.
- Bindings are single-provider per binding: `[env.<id>] provider = "pixi"` with typed
  `manifest` (default `pixi.toml`), `lockfile` (default `pixi.lock`), `environment`
  (default `default`), or explicit `provider = "system"`; `[exec.<id>] provider = "host"`;
  `[deps.<id>]` with `provider = "vcpkg"|"conan"` and optional typed
  `manifest`/`lockfile`/`profile`/`triplet`/`toolchain`/`tool`/`tool_version`/`conan_home`
  fields (plus optional `[defaults].toolchain`). Multiple named bindings are selectable
  per target/task; `system` never silently substitutes locked Pixi.
- Targets resolve `env` and `exec` explicitly from own fields or `[defaults]`; `deps`
  optional. `requires_host` supported. Typed adapter selectors only (CMake preset/native
  target; Cargo package/profile/features native names; Phase 2b language adapters:
  Python/Node/Gradle package, dotnet profile/native_target, Flutter/SwiftPM
  package/profile/native_target, Colcon package/profile); raw build flags/link options/
  dependency versions forbidden. Phase 2c adds optional target/task
  `prerequisites = { libc, glibc_min, libstdcxx_min, linux_kernel_min, distro_constraint }`
  (same closed object as artifact/provenance `platformPrereqs`; validation errors fail
  config with exit 2). Before execution, active targets/tasks are checked against the
  probed host profile: unmet prerequisites fail with
  `POLYORCH_PLATFORM_PREREQUISITE_UNSATISFIED` exit 2, `requires_host` or an unsupported
  host platform slice fails with `POLYORCH_PLATFORM_UNSUPPORTED_CAPABILITY` exit 3, and
  `doctor` reports host probe facts plus failing target checks.
- Typed `needs`: `target:<id>` (default build), `target:<id>#<verb>`, `task:<id>`,
  `artifact:<target>/<artifact-id>` (canonical artifact ref format; `<artifact-id>` key
  grammar fixed in schema). Explicit edges only; adapters never auto-infer cross-target.
- Native manifests own internal dependencies/locks; compiler flags, dependency versions,
  link options, build semantics stay native.
- `schema` integer exact-match; `polyorch` semver requirement; migrations explicit
  `polyorch migrate` (future, never auto-edit); plugin table `[plugins.<id>]` (kind/
  command array/env/pass_env/secrets) validated by typed plugin schema.
- `init` generates a v1-valid template; `doctor` checks Pixi/CMake/Cargo (and Phase 2b
  uv/pnpm/dotnet/gradle/flutter/swift/colcon) presence, lock, platform/host-prerequisite
  probes, target prerequisites/requires_host hints, plugins, run/cache dir permissions and
  prints fix hints. Neither installs a
  Rust/C toolchain or performs repository bootstrap; that is `./bootstrap.sh` on the
  PolyOrch repo itself (D65, v1 Linux x64, `-h`/`--help`, A+ system compiler
  probe/consent auto-install, `--install-compiler`/`--no-install-compiler`,
  invocation-scoped `--mirror cn`, existing `CC`/virtual-env reuse).

Illustrative v1-valid example (future-phase providers/plugins marked separately):

```toml
[workspace]
name = "acme"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"
platform_set = "linux"

[platform_sets.linux]
platforms = ["linux-x64"]

[targets.cpp_core]
adapter = "cmake"
manifest = "native/CMakePresets.json"
preset = "release"

[targets.host]
adapter = "cargo"
manifest = "crates/host/Cargo.toml"
package = "host"
profile = "release"
needs = ["target:cpp_core"]

[env.dev]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[exec.host]
provider = "host"

[tasks.copy_assets]
kind = "copy"
from = ["frontend/dist/"]
to = "out/www/"
exclude = ["**/*.map"]

[tasks.link_lib]
kind = "link"
mode = "symlink"
from = "build/libengine.so.1"
to = "out/lib/libengine.so"
needs = ["target:cpp_core#build"]

[tasks.gen_bindings]
kind = "exec"
script = "tools/gen_bindings.js"
runtime = "js"
args = ["--format", "json"]
inputs = ["idl/**/*.idl"]
outputs = ["generated/"]
limits = { time = "60s", memory = "256MiB", stack = "1MiB" }
needs = ["target:cpp_core#build"]

[tasks.release_ready]
kind = "group"
needs = ["target:host#test", "task:gen_bindings", "task:copy_assets", "task:link_lib"]
```

### Tasks and Operations

- `native`: adapter forwarder with `target` + `verb`; no duplicated build semantics.
- `group`: `needs` only aggregation/gate task (used for release-ready aggregation).
- `copy`: `from`/`to`/`exclude`/`replace`; `to` is the declared output; workspace-relative
  fd-relative confinement (`openat2`/dirfd fallback), reject special/multi-link sources,
  symlink rules inside workspace, glob dialect fixed (`*`,`**`,`?`,`[chars]`, `/`
  separated, case-sensitive Linux v1, sorted, no brace/extglob), non-empty directory
  merge/replace fails, `replace` atomic only for file/symlink/empty dir.
- `link`: filesystem symlink/hardlink (`mode`, `from`, `to`, `replace`); workspace-
  confined; hardlink same-filesystem regular file; never silently downgraded to copy.
- `exec`: command array (no shell/`$`/glob expansion) OR workspace JS/ES module
  (`script` + `runtime = "js"`, embedded official QuickJS `2026-06-04`, optional literal
  `args`); no archive/packaging built-in; native tools/packagers run via adapter or exec.
- Built-in operations: one Rust registry exposes `copy`/`link` as TOML task, leaf CLI
  (`polyorch fs copy|link`), and JS host (`polyorch.fs.*` + generated `.d.ts`); host fs
  primitives share core fd-relative layer/workspace read/declared-output writes.
- JS script host contract (D64 #7, action extension): workspace-only relative ES
  modules (no bare/node_modules/absolute/escape), no `std`/`os`/bytecode, no implicit
  shell/child-process/network; read-only task context; deterministic TZ/clock/seeded
  PRNG; default limits 60 s/256 MiB/1 MiB stack/16 MiB log-event buffer; sync fs API;
  redacted logs/error mapping; runner is resource/fault isolation not security sandbox.
  Declared JS actions may opt into `permissions = ["process"]`, exposing
  `polyorch.process.run({ program, args, cwd?, env?, passEnv?, secrets?, timeoutMs? })`:
  argv-only (no shell), clean provider env plus explicit allowlists/secrets, workspace-
  confined cwd, bounded stdio, timeout/cancel process-tree kill, and secret redaction.
  Spawned native tools are trusted host processes with user privileges, not OS-
  sandboxed; plain task scripts stay process-denied. JS/config digests enter lock input
  digests and frozen verification.
- Environment/security (D64 #10): default clean provider env + literal `env`; host vars
  only `pass_env` (missing fails), secrets only `secrets` (missing fails); precedence
  `task.env` > `secrets` > `pass_env` > provider env > platform defaults; streaming
  literal redaction before persistence/emission with `<redacted:NAME>`; documented
  non-guarantees for encoded/binary/task-written artifacts; secret names only in
  provenance; no implicit hooks.

## Locked and Frozen Modes (D64 #1/#2)

`polyorch.lock` is a **portable per-platform resolution lock**: schemaVersion,
informational `generatedBy` (excluded from identity), explicit input digests, platform
slices (target graph digest, adapter contract ids, provider lock identities, logical tool
identities, environment snapshot/`locked`, concrete QuickJS version+snapshot, artifact
plan), no output content digests, no host paths/executable digests (those live in
`.polyorch/local-state.json`/provenance). Reformat-invariant JCS comparison; host A lock
validates on host B different path; CLI/adapter patch upgrades do not churn identity.

- **default:** read-only probes, may resolve/materialize envs and write lock atomically.
- **`--locked`:** lock must match; never modifies lock; may materialize locked missing
  environments (`materializeLocked`; Pixi `pixi install --locked`) and download locked
  packages; no implicit tool-binary download; explicit `system` only if already selected
  (recorded non-hermetic).
- **`--frozen`:** locked + PolyOrch performs no network/download/install/environment/lock
  writes; tools/environments must already exist and verify (`verifyLocked`; managed digest
  / host version+local digest); non-hermetic/system rejected; dev overrides rejected;
  embedded QuickJS needs no download; allowed writes are task outputs, logs/events,
  provenance/local state under `.polyorch/`. Action JS/config presence and digests are
  verified; requested actions may run the embedded JS runtime locally (spawned child
  tools keep the host/network caveat), `plan`/`--dry-run` never execute scripts, `deploy`
  is always rejected, and provider SDK export uses only verified existing state/pure copy
  or fails closed. Host execution is not claimed OS-hermetic; native tools may still
  access host/network unless projects enforce offline; adapters pass offline flags
  (Cargo `--locked --offline`), never map PolyOrch `--frozen` to Pixi's weaker `--frozen`.
- **`hermetic`** reserved for future sandboxed execution; host v1 never claims it.
- `plan`/`--dry-run` use only read-only probes; CMake configure explicit.
- Dirty tracked/untracked/submodule worktrees and default-mode dev overrides do not
  block normal execution: release-guard findings are warning diagnostics and provenance
  origin is `dev`; only a clean exact-tagged commit with matching lock yields `release`.
  `--locked`/`--frozen` still reject dev overrides and digest mismatches.

Leaf commands: `polyorch fs copy --from <path>... --to <path> [--exclude <glob>...]
[--replace] [--json]`; `polyorch fs link --mode symlink|hardlink --from <path> --to
<path> [--replace] [--json]`; share operation schema/locking, single JSON envelope,
validation failures exit 2 / runtime I/O exit 1. The managed-install `--replace` flag is
scoped separately from these `fs copy`/`fs link` flags and leaves their behavior
unchanged.

See [`../architecture.md`](../architecture.md) §6/§7 and
[`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md)
§3-§4/§7 for full contracts.

## Related Docs

- [`../architecture.md`](../architecture.md)
- [`./adapters.md`](./adapters.md)
- [`./environment.md`](./environment.md)
- [`./outline.md`](./outline.md)
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §3, §4, §7
- [`../plans/next-gen-orchestrator/PLAN.md`](../plans/next-gen-orchestrator/PLAN.md)

## External Source Notes (C2)

- RFC 8785 JSON Canonicalization Scheme — https://www.rfc-editor.org/rfc/rfc8785.html
- JSON-RPC 2.0 — https://www.jsonrpc.org/specification
- QuickJS (official Bellard 2026-06-04, MIT) — https://bellard.org/quickjs/
- Platform prerequisite practice (PEP 600 glibc tags; Pixi virtual packages) — https://peps.python.org/pep-0600/, https://pixi.prefix.dev/latest/workspace/system_requirements
- LSP/MCP/BSP/JSON-RPC protocol precedents — https://microsoft.github.io/language-server-protocol/specifications/specification-current, https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio, https://build-server-protocol.github.io/docs/specification


## D82 Toolchain and Environment Integration (2026-12-23)

Root and `examples/tutorial` workspaces default to a pinned `pixi` environment with
committed `pixi.toml`/`pixi.lock`; release archives bundle the pinned `pixi` executable
beside `polyorch` (sibling resolution wins deterministically, host PATH fallback remains
for development trees). `--env <binding-id>` selects one declared static `[env.*]`
binding without rewriting TOML or lock identity; default/`--locked` materialize only
active bindings, while `plan`/`--dry-run`/`--frozen` remain read-only. Target and task
child environments use the selected provider's clean delta only (provider `PATH`,
in-prefix activation PATH entries, compiler/flag/`DOTNET_*`/`CARGO_TARGET_*_LINKER`
activation variables; `system` is the explicit host fallback). Node targets accept an
explicit typed `package_manager` selector (`pnpm` default, `npm`, `yarn`); Python stays
on `uv` + `uv.lock` with no separate pip-style env provider. `polyorch env install`
prewarms; there is no global PolyOrch offline flag (use `--frozen` for no-network
verify-only). Doctor target checks search the bound environment and require C and C++
compilers for CMake; `doctor --env <id>` marks only that binding active. In the TUI,
Environment nodes support session-only `Activate` (linked `--env` + `--toolchain`
override; no config writes) and `Reset to default` (clears the override back to startup
flags or config defaults); switching is disabled while an execution runs and refreshes
list/graph/doctor with effective flags. `polyorch tool` remains the explicit managed
store; release archives bundle only pixi, not prepared environments.
