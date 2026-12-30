# MCP Usage Status and Watch CLI Plan

> **Status: adjudicated 2026-12-30 (24/24 rulings user-adjudicated one by one;
> revised after the first expert-panel review and the second expert-panel
> re-review; implementation landed in local commits 2026-12-30, not
> pushed; upstream pin unchanged).** All rulings were presented one at
> a time in plain text with the community/long-term/recommendation lenses. This
> document records rulings, adopted panel fixes, the execution plan, and the
> local verification state; it is not a push, pin-bump, or release claim.
> Push/pin/evidence memory updates remain separately authorized gates.

**Goal:** Add a read-only MCP usage view to the CLI, showing per-server status and
actual tool-call activity from the existing standalone usage report, with an opt-in
watch mode, without introducing a daemon, a new metrics store, or violating the
AgentsKit/core host-database boundary.

**Architecture:** AgentsKit (upstream submodule `tools/AgentsKit`) owns the generic
`agents-kit mcp usage` CLI command, watch/format/error behavior, and its tests; the
standalone report remains the only host-session database reader. PolyOrch's
`./polyorch.sh mcp usage` is a thin forwarder to the AgentsKit CLI through
`scripts/agents/mcp_cli.py`; PolyOrch keeps its repo-specific
`mcp status/pins/setup/sync/index` host-provisioning commands.

**Tech stack:** Python 3.8+ standard-library AgentsKit CLI, standalone stdlib
`mcp-usage-report.py` (schema 1), PolyOrch bash front door + thin Python forwarding
and tests, Markdown docs EN/zh-CN mirrors.

## Baseline

- `tools/AgentsKit/scripts/agents/mcp-usage-report.py` and
  `tools/AgentsKit/templates/mcp-usage-report.py.tmpl` implement the read-only
  OpenCode usage report, schema 1 JSON, privacy allowlist, snapshot/stamp
  validation, and fixed error codes (20 distinct `ReportError` literals: 12 fatal,
  8 transient; 5 warning codes in `warnings[]`).
- `sync` materializes the report to
  `.cache/agents-kit/tools/mcp-usage-report.py` when at least one MCP server is
  enabled and writes `.cache/agents-kit/mcp-sync.json` under the resolved target
  root.
- `tools/AgentsKit/docs/adr/0046-mcp-guidance-and-usage-audit.md` defines the
  standalone advisory report contract and forbids core SQLite/report imports and
  host-session reads in `check`/`sync`/`init`.
- `polyorch.sh:15-17` saves `INVOKED_PWD`, resolves `ROOT`, and `cd`s to `ROOT`;
  `polyorch.sh:199-201` dispatches `mcp` to `scripts/agents/mcp_cli.py`, whose
  current actions are `status|pins|setup|sync|index`; its help also lists the
  action set. Both top-level help surfaces (`polyorch.sh` header and help text)
  need the `usage` entry.
- `scripts/check.sh:111` defines `gate-agents` as
  `python3 scripts/agents/agents-cli.py check && python3 scripts/agents/agent-lint.py && python3 scripts/agents/test_agents.py`;
  the script has 38 legs.
- `tools/AgentsKit/scripts/dev.py` currently spawns
  `[sys.executable, "-m", "agents_kit"] + args` with `subprocess.call` and builds
  `PYTHONPATH` from inherited env plus the AgentsKit checkout.
- The upstream AgentsKit checkout has local commits not yet pushed; the PolyOrch pin
  still records `bff8b607536d15425de6bd409641b1d0d6ca624f` in
  `docs/governance/agentskit-status.json`; `agentskit-boundary` is therefore the
  expected single red leg (37/38) until an authorized push/pin bump.

## Adjudication Ledger (2026-12-30, user-adjudicated one by one)

| # | Decision | Ruling | Key note |
|---|---|---|---|
| 1 | CLI entry point | **A** | Add `./polyorch.sh mcp usage`; keep `mcp status` fast/deterministic for pin/install/probe |
| 2 | Display scope | **A** | Usage-only; no pin/probe merge; derived memory judged by `calls`/`sessions`, not `unused` |
| 3 | Refresh/data path | **B** | One-shot default plus opt-in watch reusing report snapshot; periodic snapshot polling, not real-time top; no daemon/OTel/incremental reader yet |
| 4 | Watch display/interval | **A** | In-place ANSI redraw; default 30s, minimum 5s; header shows interval, refresh time, window, `snapshot polling` |
| 5 | Command name/alias | **A** | Only `mcp usage --watch` + `--interval`; no `mcp top` alias |
| 6 | Watch failure behavior | **C** | Config/stamp/parameter errors fail-fast exit 2; first failure exit 2; transient errors keep last frame with explicit `STALE since ...` + code and retry |
| 7 | Implementation ownership | **A** | Generic `agents-kit mcp usage` lives in AgentsKit upstream; PolyOrch main repo is a thin forwarder |
| 8 | Default window | **A** | Default `--since 7d`, matching existing report contract |
| 9 | `--now` with watch | **A** | Real current-time sliding window; `--watch` + `--now` mutually exclusive exit 2; `--now` one-shot only |
| 10 | Error classification | **B** | Explicit transient whitelist; everything else, including unknown codes, fatal fail-fast |
| 11 | Missing report script | **A** | Only materialized cache; missing -> exit 2 with `sync` hint; no source fallback or auto-sync |
| 12 | TTY/argument validation | **A** | Strict exit 2 validation; no automatic degradation |
| 13 | Human renderer ownership | **A** | CLI renders one human table from schema-1 JSON for one-shot + watch; report script/template unchanged; state vocabulary `ok/derived/ineligible/unused`; warnings separate |
| 14 | Error protocol + code sync | **A** | CLI always invokes report with internal `--json`; unified schema-1 error envelope; AST/source scan extracts all `ReportError("...")` literals to sync fatal/transient sets; malformed/spawn protocol failures fatal |
| 15 | Watch terminal contract | **A** | Requires stdout TTY; rejects unset/empty/`dumb` `TERM` and non-empty `CI`; main-screen ANSI clear/redraw; hide/restore cursor; Ctrl-C exits 130 and reaps child; sleep-after-completion no overlap; interval integer 5..86400; `NO_COLOR` no-op |
| 16 | PolyOrch forwarder/help | **B** | `scripts/agents/mcp_cli.py` owns thin `usage` action forwarding to pinned submodule helper via `sys.executable` argv `shell=False`; honors `POLYORCH_AGENTSKIT_DEV` as explicit dev/test trust override; no PATH lookup; missing helper exit 1 fixed message; help owners and README mirrors defined |
| 17 | Cache trust + subprocess hardening | **A** | Path confinement/symlink ancestors/canonical containment + template SHA-256 every invocation; `sys.executable -I`/`shell=False`; closed env allowlist; argument validation; bounded timeout/terminate/kill/reap process group; no overlap |
| 18 | P-mode/workspace paths | **A** | Support `--source` (mapped to report `--source-dir`), `--target-root`, `--targets`; resolve cache/stamp/containment against resolved `target_root`; pass mapped flags to report |
| 19 | Acceptance fixture + `--db` | **A** | Expose/pass through report `--db PATH`; automated acceptance uses synthetic SQLite fixtures + temp repo; optional real-host DB smoke records explicit SKIP if unavailable |
| 20 | Windows watch scope | **A** | First-slice watch POSIX-only; Windows `--watch` fail-closed exit 2 fixed error; Windows one-shot human/JSON remains supported |
| 21 | Hard-timeout outcome | **A** | CLI hard timeout = effective report timeout (same validated env key, default 60s) + fixed 15s grace; timeout kill/reap normalizes to transient `TIMEOUT` (watch keeps last frame + retries; one-shot exit 2); invalid timeout config fails fast `USAGE_INVALID` before spawn |
| 22 | PolyOrch missing-helper + `--json` | **A** | Missing/invalid forwarder helper is a pre-dispatch forwarding failure: fixed stderr + exit 1, even with `--json`; no schema-1 JSON envelope; upstream CLI failures alone use schema-1/exit 2 |
| 23 | `--repo` through front door | **A** | PolyOrch default root is its checkout; explicit `--repo PATH` forwarded override wins; relative `--repo` resolves against caller invocation cwd; `-h` always first priority |
| 24 | Warning-code sync | **A** | Error and warning code sets both source-synced; error sets exact AST `ReportError` extraction; warning set exact extraction of the five `warnings.append({"code": ...})` literals (incl `AMBIGUOUS_TOOL_NAME`); runtime unknown warnings pass through safely |

## Required Help Surfaces

| Surface | Required content | Owner |
|---|---|---|
| `./polyorch.sh -h` | Concise command list including `mcp <sub> ... usage` (update header comment and help text) | PolyOrch `polyorch.sh` |
| `./polyorch.sh mcp -h` | Action list `status|pins|setup|sync|index|usage`; note `usage` is forwarded to AgentsKit, default repo = PolyOrch checkout, explicit `--repo PATH` overrides; exit-code summary including pre-dispatch helper failure exit 1 | PolyOrch `scripts/agents/mcp_cli.py` |
| `./polyorch.sh mcp usage -h` | Forwarded upstream detailed help: flags, defaults, mutual exclusions, path-resolution rules, exit codes, examples; EN/zh-CN | AgentsKit upstream |
| `agents-kit mcp -h` | Action list including `usage`; EN/zh-CN | AgentsKit upstream |
| `agents-kit mcp usage -h` | Full flags/defaults/exclusions/path rules/exit codes/examples; EN/zh-CN | AgentsKit upstream |

- `-h/--help` has first priority in parsing via an explicit raw-argv pre-scan before
  any validation/parsing: works with invalid or mutually exclusive tokens
  (`--interval nope -h`, unknown flag before `-h`, `--watch --json -h`), non-TTY,
  missing cache, missing/unset `TERM`, `CI` set, or unavailable platform watch; exits
  0 and does not execute the report or read the host DB.
- `-h` pre-scan exception: PolyOrch missing/invalid forwarder helper is a
  pre-dispatch failure (`mcp -h` still lists `usage`; `mcp usage -h` produces the
  fixed helper-error stderr + exit 1 because upstream help is unavailable).
- Inherited AgentsKit global flags `--repo`, `--kit-bin`, `-v`, `--lang` are
  documented in `mcp usage -h`. PolyOrch front door default repo is its checkout;
  explicit `--repo PATH` overrides it (Adjudication 23). Missing/option-like
  `--repo` values are rejected exit 2, never silently defaulted.
- PolyOrch `README.md` and `README_zh.md` command lists are updated with `usage`;
  upstream Task 4 updates AgentsKit EN/zh-CN docs.

## CLI Contract

### Command surfaces and forwarding

- Upstream: `agents-kit mcp usage [FLAGS]`.
- PolyOrch: `./polyorch.sh mcp usage [FLAGS]` dispatches to
  `scripts/agents/mcp_cli.py`, which forwards to the pinned helper
  `tools/AgentsKit/scripts/dev.py --repo <resolved repo> mcp usage <forwarded args...>`
  using `sys.executable`, argv list, `shell=False`.
- **Repo and cwd resolution:** PolyOrch front door default repo is its checkout
  root. Explicit `--repo PATH` is forwarded and overrides that default; relative
  `--repo` resolves against the caller's invocation cwd, which `polyorch.sh`
  preserves for `usage` forwarding (same original-cwd mechanism already used for
  `cli`/`tui`, e.g. passed as `POLYORCH_INVOKED_PWD`; `mcp` actions other than
  `usage` keep existing cwd behavior).
- **Helper acceptance predicate:** default helper must be
  `<ROOT>/tools/AgentsKit/scripts/dev.py`, an existing regular non-symlink file;
  `POLYORCH_AGENTSKIT_DEV` (existing dev/test trust override, documented in Task 5)
  may point to an existing regular non-symlink file. Any missing/non-regular/
  symlink/escaping path is a pre-dispatch failure: fixed stderr message + exit 1,
  even with `--json` (no schema-1 envelope, no report execution, no PATH lookup of
  installed `agents-kit`).
- **Signal/TTY transparency:** the PolyOrch -> `dev.py` -> AgentsKit -> report
  chain must be signal- and TTY-transparent. On POSIX, PolyOrch `usage` forwarding
  uses `os.execv`/exec-replacement and upstream `dev.py` exec-replaces the AgentsKit
  CLI (`os.execve`) rather than `subprocess.call`; stdio/terminal stay inherited,
  no wrapper traceback, and Ctrl-C reaches the CLI/report once. Windows forwarder
  keeps subprocess wait with signal forwarding/exit-status propagation. `dev.py`
  must not inherit host `PYTHONPATH`/`PYTHONHOME` when building its child env (set
  its own checkout path only); PolyOrch gate tests scrub them as defense-in-depth.
- `mcp status/pins/setup/sync/index` remain PolyOrch-owned and unchanged.
- No `mcp top` alias.

### Flags and defaults

Validation order is frozen: (1) raw-argv `-h/--help` pre-scan -> help exit 0;
(2) argument parsing/value validation (including `--json` error shape,
`--watch --json`, `--watch --now`, `--interval`, `--lang`, `--repo`, path values);
(3) watch platform check (Windows fail-closed); (4) watch TTY/`TERM`/`CI` checks;
(5) cache/stamp preflight integrity/confinement; (6) report invocation.

- `--repo PATH`: inherited global; PolyOrch default checkout root, explicit override
  wins; relative path resolves against caller invocation cwd (direct upstream CLI:
  its cwd); missing value/next-token option-like value rejected exit 2.
- `--since DURATION`: default `7d`; delegates to report duration parser.
- `--now ISO8601`: one-shot only; rejected with `--watch` (exit 2).
- `--server NAME`: repeatable filter (reject NUL/control/newline/leading `-`).
- `--all-projects`: explicit opt-in.
- `--db PATH`: explicit report DB path pass-through; relative path resolves against
  the resolved repo root (documented base, same as P-mode paths); report performs
  file type/snapshot bounds/privacy checks; no default host DB read in automated
  tests.
- P-mode: `--source PATH` mapped to report `--source-dir`, `--target-root PATH`,
  `--targets PATH`; relative paths resolve against the resolved repo root; resolved
  `target_root` (default resolved repo) is the root for cache/stamp/containment.
  The CLI always passes the resolved repo as `--repo <absolute>` to the report
  child; user `--source` path is never passed under report's `--source` adapter
  flag (adapter source remains report default unless a future approved flag).
- `--lang en|zh-CN`: strict validation matching report contract; explicit invalid
  `--lang` (and invalid `AGENTS_KIT_LANG` when no explicit value) fails fast
  `USAGE_INVALID` exit 2 before spawn (no silent warning fallback for `mcp usage`);
  resolved language is passed to report; CLI human/table/watch/help output
  localized EN/zh-CN.
- `--json`: one-shot schema-1 JSON; rejected with `--watch` (exit 2). Argparse/
  validation failures under `--json` emit the schema-1 error envelope on stdout,
  exit 2; raw-argv presence of `--json` selects this shape even when other flags
  are invalid.
- `--watch`: opt-in periodic snapshot view; POSIX only in first slice.
- `--interval SECONDS`: integer only, default 30, min 5, max 86400; requires
  `--watch` (exit 2 otherwise); non-integer/zero/negative/over-limit rejected.
- `-h/--help`: first-priority; see Required Help Surfaces.
- Additional report flags (`--snapshot-mode`, bounds overrides) remain deferred.

### Output, error protocol, and sanitization

- CLI always invokes report with internal `--json`; parses exactly one schema-1
  JSON object from stdout; stdout is the only data/error channel; report stderr is
  discarded (`DEVNULL`), never treated as contract input or forwarded raw.
- User `--json` success: output report schema-1 success JSON unchanged except
  deterministic sanitization of report-derived display strings. User `--json`
  report failure: schema-1 error envelope on stdout, exit 2.
- User `--json` CLI failure (validation/argparse/cache/integrity/protocol/watch
  platform): same schema-1 error envelope
  `{"schema":1,"ok":false,"warnings":[],"errors":[{"code","message"}]}` on stdout,
  exit 2 (never the legacy AgentsKit `{"ok":false,"error":...,"errors":1}`
  envelope). All `mcp usage` failures must be caught inside the usage handler so
  the generic dispatch legacy-error wrapper cannot trigger when `--json` is
  present; parser errors bypass default argparse `SystemExit`/English usage text.
- **PolyOrch forwarder exception (Adjudication 22):** missing/invalid forwarder
  helper is pre-dispatch fixed stderr + exit 1, even with `--json`, no JSON
  envelope; upstream AgentsKit CLI failures alone use schema-1/exit 2.
- Upstream CLI-only fixed codes: `USAGE_REPORT_MISSING`,
  `USAGE_REPORT_INTEGRITY_ERROR`, `USAGE_REPORT_PROTOCOL_ERROR`,
  `USAGE_WATCH_UNSUPPORTED_PLATFORM`; CLI validation reuses report code
  `USAGE_INVALID` where applicable. Final localized message wording is frozen
  during implementation with EN/zh-CN catalog tests.
- Human mode: CLI renders one table from schema-1 JSON for one-shot and watch:
  server, state (`ok`/`derived`/`ineligible`/`unused` report semantics), calls,
  failures, sessions, last used, per-tool counts; derived servers show calls/sessions
  and are never marked `unused`; global warnings displayed separately; table
  headers and fixed error/hint text localized EN/zh-CN. Report JSON error messages
  are fixed-English; human mode localizes by error code instead of echoing report
  prose. `--json` passes report error envelope through (sanitized display strings).
- Watch header/STALE labels are localized via the CLI EN/zh-CN catalog; invariant
  tokens (interval number+`s`, UTC timestamp, window range, error code,
  `snapshot polling` concept) are fixed; separators `·` and `—` are fixed
  punctuation with deterministic ASCII fallback (` | `, ` -- `) when stdout
  encoding cannot encode them. English header renders as:
  `Every <N>s · last refresh <UTC> · window <since>..<now> · snapshot polling`.
- Sanitization: every report-derived string displayed in table/watch/stale/error/
  JSON output is stripped of ESC/C0/C1/OSC sequences, newlines flattened, Unicode
  bidi/format controls removed, and length bounded; report raw stderr/stack traces
  are never printed; malformed/empty/multiple JSON or stdout over 16 MiB is a fixed
  fatal `USAGE_REPORT_PROTOCOL_ERROR`.
- **Source-derived code sync (Adjudication 24):** tests parse the report script AST
  and assert:
  - extracted `ReportError("...")` literals (including multi-line calls) ==
    `REPORT_FATAL_CODES | REPORT_TRANSIENT_CODES` exactly (20 codes: 12 fatal, 8
    transient);
  - CLI-only codes above are disjoint from the extracted error set;
  - extracted warning code literals from `warnings.append({"code": "..."})` ==
    `REPORT_WARNING_CODES` exactly (currently `AMBIGUOUS_TOOL_NAME`,
    `ROW_TOO_LARGE`, `ROW_MALFORMED`, `INCOMPLETE_TOOL_CALL`,
    `UNKNOWN_TOOL_STATUS`);
  - runtime unknown report error codes are fatal; runtime unknown warning codes
    display generically and pass through non-fatally.
  Report script/template itself is not modified.

### Report invocation, cache trust, and subprocess hardening

- Cache/stamp root = resolved `target_root`. Only
  `<target_root>/.cache/agents-kit/tools/mcp-usage-report.py` is accepted; no
  symlink ancestor components (`.cache`, `agents-kit`, `tools`), final path must be
  a regular non-symlink file, canonical realpath contained under `<target_root>`.
  Stamp preflight also verifies `<target_root>/.cache/agents-kit/mcp-sync.json`
  path confinement (no symlink ancestors, canonical containment, regular
  non-symlink if present); missing stamp is left to report's `CONFIG_MISSING`.
- **TOCTOU-safe integrity check:** open the cache with `O_NOFOLLOW` (Windows: reject
  reparse points/symlinks), `fstat` regular file, check hash on that same open fd,
  and compare SHA-256 with the immutable bundled package-resource template bytes
  (ignoring `AGENTS_KIT_ASSETS` and any inherited asset override). Verify-copy the
  bytes into the parent-owned private per-invocation temp dir (0700) and execute
  that verified copy, never the original cache path. Missing/tampered/unreadable/
  path-escape -> fixed fatal `USAGE_REPORT_MISSING` or
  `USAGE_REPORT_INTEGRITY_ERROR` exit 2, no execution, hint to run sync; every
  watch tick repeats the check; mid-watch removal/tamper is fatal exit 2 (not
  STALE).
- **Private temp lifecycle:** CLI creates a per-invocation private temp dir (0700),
  sets `TMPDIR`/`TEMP`/`TMP` for the child to it, and removes it recursively after
  child exit, timeout, Ctrl-C, SIGTERM, or SIGHUP, including after kill/reap, so
  external termination cannot orphan host-DB snapshot copies in shared temp.
- **Subprocess command:** `[sys.executable, "-I", verified_copy_path, "--repo",
  resolved_repo, ...]`, `shell=False`, argv list only, `cwd=target_root`,
  `stdin=DEVNULL`, `stderr=DEVNULL`, stdout capped at 16 MiB. Reject NUL/control/
  newline values and leading-`-` values for pass-through flags; `--source` maps
  only to `--source-dir`.
- **Environment allowlist:** explicit constructed dict containing only
  `HOME`/`USERPROFILE`, `XDG_DATA_HOME`, `OPENCODE_DB`, `AGENTS_KIT_LANG`, exact
  five report keys (`AGENTS_KIT_MCP_REPORT_MAX_DB_BYTES`,
  `AGENTS_KIT_MCP_REPORT_MAX_WAL_BYTES`, `AGENTS_KIT_MCP_REPORT_MAX_ROWS`,
  `AGENTS_KIT_MCP_REPORT_MAX_VALUE_BYTES`,
  `AGENTS_KIT_MCP_REPORT_TIMEOUT_SECONDS`), `TMPDIR`/`TEMP`/`TMP` overridden to
  private temp dir, and Windows-only `SYSTEMROOT`/`WINDIR` if present. Exclude
  `PYTHON*`, `PATH`, proxies, generic secret env vars, `AGENTS_KIT_ASSETS`,
  `APPDATA`/`LOCALAPPDATA` (report does not read them).
- **Timeout formula + cleanup:** effective report timeout = validated positive
  integer from `AGENTS_KIT_MCP_REPORT_TIMEOUT_SECONDS` (same parsing rules,
  default 60s; invalid -> fail fast `USAGE_INVALID` exit 2 before spawn); CLI hard
  deadline = effective timeout + 15s grace. On deadline/Ctrl-C/SIGTERM/SIGHUP:
  terminate process group (POSIX new session/process group; grace ~2s; kill/wait/
  reap tree), remove private temp dir, normalize deadline kill to transient
  `TIMEOUT` error (watch keeps last frame + `STALE ... — TIMEOUT` and retries;
  one-shot exit 2 schema-1 `TIMEOUT`). Windows one-shot uses
  `CREATE_NEW_PROCESS_GROUP` plus explicit
  `%SystemRoot%\System32\taskkill.exe /PID <pid> /T /F` fallback (no PATH lookup),
  wait/reap, seam-tested without a Windows host. Watch refresh is single-flight:
  interval is sleep-after-completion, no overlap/replay.

### Watch terminal and cadence contract

- Platform: POSIX only in first slice (`os.name != "nt"` and
  `sys.platform != "win32"`); Windows `--watch` fails with fixed
  `USAGE_WATCH_UNSUPPORTED_PLATFORM` exit 2; Windows one-shot human/JSON remains
  supported.
- TTY/env: `sys.stdout.isatty()` must be true; stdin need not be TTY; reject
  unset/empty/`dumb` `TERM` (case-insensitive) and non-empty `CI`; `NO_COLOR` is a
  no-op for clear/cursor control (no color used by default).
- Screen: main screen only, no alternate screen; each redraw emits
  `\x1b[H\x1b[2J`; hide cursor `\x1b[?25l` while looping and restore
  `\x1b[?25h` in every exit path (success/fatal/first failure/transient retry
  stale still looping/Ctrl-C/SIGTERM/SIGHUP); header localized per Output contract
  with interval, last refresh UTC, window, snapshot polling.
- Frames: success redraws full table; transient error redraws header + last
  successful table + `STALE since <last_success_utc> — <CODE>`; next success
  removes STALE; fatal/first failure restores cursor, outputs fixed localized
  stderr error, exits 2; Ctrl-C terminates/reaps current report child, restores
  cursor, exits 130; SIGTERM/SIGHUP restore cursor, kill/reap, remove private temp,
  exit 143/129 respectively; no wrapper traceback through PolyOrch chain.
- Cadence: interval is wait after previous report completes (not fixed start
  schedule); no overlap; long report (e.g. up to hard timeout) delays next start
  by actual duration + interval; header reflects actual last refresh time.
- Error classification:

| Class | Report codes / CLI errors | Watch behavior |
|---|---|---|
| Fatal | Report: `USAGE_INVALID`, `USAGE_SOURCE_UNSUPPORTED`, `CONFIG_MISSING`, `CONFIG_STALE`, `CONFIG_UNVALIDATED`, `SCHEMA_UNSUPPORTED`, `DB_INVALID`, `DB_TOO_LARGE`, `DB_UNSUPPORTED`, `ROW_LIMIT_EXCEEDED`, `SNAPSHOT_SOURCE_ACTIVE_WAL`, `SNAPSHOT_SOURCE_HOT_JOURNAL`, any unknown/unlisted report code. CLI-only: `USAGE_REPORT_MISSING`, `USAGE_REPORT_INTEGRITY_ERROR`, `USAGE_REPORT_PROTOCOL_ERROR`, `USAGE_WATCH_UNSUPPORTED_PLATFORM` | Immediate error + exit 2 (no execution for preflight errors); first failure exits 2 |
| Transient | Report: `DB_NOT_FOUND`, `DB_UNREADABLE`, `DB_DISCOVERY_FAILED`, `SNAPSHOT_FAILED`, `SNAPSHOT_INVALID`, `TIMEOUT`, `DISK_SPACE_CHECK_FAILED`, `INSUFFICIENT_DISK_SPACE`; CLI hard-deadline kill normalized to `TIMEOUT` | Keep last frame, redraw with `STALE since ... — CODE`, retry next interval; no frame yet -> exit 2 |
| Warnings | `AMBIGUOUS_TOOL_NAME`, `ROW_TOO_LARGE`, `ROW_MALFORMED`, `INCOMPLETE_TOOL_CALL`, `UNKNOWN_TOOL_STATUS`, any unknown warning code pass-through | Display separately, never kill watch/exit; source-synced known set |

- POSIX terminal resize/width truncation details and real Windows watch support are
  deferred (see Open Items); fixed ANSI sequences, cursor restore, signal exits,
  localization encoding fallback, and width handling are tested on POSIX PTY and
  injectable seams.

## Automated Test and Acceptance Matrix

The plan is not ready for implementation until this matrix is expanded into real
test files and negative proofs. Every new behavior must have a failing test
observed red before implementation and green after; no feature is accepted on a
manual check alone. Exact test files:

- Upstream CLI/watch/security: `tools/AgentsKit/tests/test_mcp_usage_cli.py`
- Upstream boundaries: `tools/AgentsKit/tests/test_boundaries.py`,
  `tests/test_packaging.py`, `tests/test_desired_parity.py`,
  `tests/test_mcp_usage_report.py`
- PolyOrch forwarding/help/docs: `scripts/agents/test_mcp_usage_cli.py`,
  `scripts/agents/test_agents.py`, wired into `scripts/check.sh` `gate-agents`

| Area | Required automated coverage | Negative proof / red-green expectation | Run path |
|---|---|---|---|
| CLI parser/flags/help | Per-surface help content (`polyorch.sh -h`, `mcp -h`, `mcp usage -h`, `agents-kit mcp -h`, `agents-kit mcp usage -h`); raw-argv `-h` beats invalid/unknown/mutually-exclusive tokens (`--interval nope -h`, `--bogus -h`, `--watch --json -h`), non-TTY, missing cache/TERM/CI; defaults (`--since 7d`, `--interval 30`); repeatable `--server`; P-mode flags; `--db`; `--all-projects`; `--lang` strict EN/zh-CN; inherited globals; `--repo` override and missing/option-like value rejection; validation order | Plant missing help line/flag/default/mutex/exit code, wrong `-h` pre-scan precedence, missing EN/zh mirror, `--repo` valueless silent default; assert red then green | `tools/AgentsKit/tests/test_mcp_usage_cli.py`; `scripts/agents/test_mcp_usage_cli.py` |
| Arg/TTY/TERM/platform validation | `--watch`+`--json` exit 2; `--watch`+`--now` exit 2; `--interval` without `--watch` exit 2; interval non-int/0/negative/4/86401 exit 2; non-TTY; unset/empty/`dumb` TERM; non-empty CI; Windows `--watch` fixed exit 2; `NO_COLOR` no-op; validation-order precedence; `-h` in all those conditions works; argparse unknown flag/missing value/`--watch --json` produce schema-1 JSON envelope on stdout with exit 2 under `--json`, localized fixed stderr otherwise | Plant permissive parser/non-TTY acceptance/platform branch, wrong error shape, raw argparse English output, validation-order inversion; assert red; assert no DB/report execution/files changed | `tools/AgentsKit/tests/test_mcp_usage_cli.py` injected platform/tty/term/env/raw-argv seams |
| One-shot report protocol | Internal `--json` invocation; schema-1 success pass-through; human table rendered from JSON; state labels `ok/derived/ineligible/unused`; derived calls/sessions never unused; warnings separate; `--lang` localized table/header/error; report errors parsed from JSON; CLI error schema-1 envelope; malformed/empty/multiple JSON, oversized stdout >16 MiB, spawn failure, unexpected exit code, stderr flood -> fixed fatal `USAGE_REPORT_PROTOCOL_ERROR`; raw stderr never echoed; sanitization ANSI/OSC/C0/C1/newline/long-line/bidi/format-control canaries; report JSON errors fixed-English in `--json` and localized by code in human mode | Plant secret/ANSI/bidi canary in report output/env, wrong envelope shape, dispatch legacy envelope escape, missing state mapping, unbounded output; assert red | `tools/AgentsKit/tests/test_mcp_usage_cli.py`; fixture reuse in `tools/AgentsKit/tests/test_mcp_usage_report.py` |
| Error-code sync | AST parse extracts all single/multi-line `ReportError("...")` literals; exact equality with `REPORT_FATAL_CODES | REPORT_TRANSIENT_CODES`; CLI-only set disjoint; AST/source extract all 5 `warnings.append({"code": ...})` literals (incl `AMBIGUOUS_TOOL_NAME`) exact equality with `REPORT_WARNING_CODES`; runtime unknown error code fatal; runtime unknown warning code displayed and pass-through; report script/template unchanged | Plant extra/missing/renamed error literal and extra/missing/renamed warning literal in temp fixture; assert sync tests red; restore green; plant unknown warning and observe non-fatal display; plant unknown error and observe fatal | `tools/AgentsKit/tests/test_mcp_usage_cli.py`; `tools/AgentsKit/tests/test_mcp_usage_report.py` |
| Cache/stamp trust/confinement | Only `<target_root>/.cache/agents-kit/tools/mcp-usage-report.py` accepted; `O_NOFOLLOW` fd + fstat/hash same fd; symlink final/symlink ancestor/canonical escape/reparse-point rejection; tampered/missing/unreadable -> fixed exit 2, no execution, sync hint; template trust ignores `AGENTS_KIT_ASSETS` override; verified copy executed from private temp (swap between check/exec cannot change executed bytes); stamp path symlink/ancestor/escape fatal; every watch tick rechecks; mid-watch delete/tamper fatal exit 2 | Plant malicious cache variant, matching tampered cache + `AGENTS_KIT_ASSETS` override, symlink ancestor, swap/symlink race fixture, stamp escape, missing/tampered sync hint; assert no child process/DB sentinel read and red-before-green | `tools/AgentsKit/tests/test_mcp_usage_cli.py` temp repos |
| Subprocess hardening/lifecycle | `sys.executable -I`, argv list, `shell=False`, cwd=target_root, stdin/stderr `DEVNULL`, stdout cap; env exact allowlist (sentinel `PYTHONPATH`/secret/`PATH`/`AGENTS_KIT_ASSETS`/`APPDATA` excluded; allowed keys pass); argument NUL/control/leading `-` rejected; `--source` maps to `--source-dir` and never passed as report `--source`; resolved `--repo` passed to child; relative `--db` resolved against repo; timeout formula effective+15s, invalid timeout fail-fast; hung child killed/reaped/group tree cleaned and normalized transient `TIMEOUT` (watch STALE+retry, one-shot exit 2); private temp dir 0700 created and snapshot sentinel removed after timeout/Ctrl-C/SIGTERM/SIGHUP; Windows one-shot seam asserts `CREATE_NEW_PROCESS_GROUP` + explicit `taskkill.exe /T /F` path/no PATH lookup; no overlap; mid-watch cache removal fatal | Plant sentinel secret env accessible to child, option injection value, wrong `--source` argv mapping, missing `--repo` child arg, hanging/sleeping child/leaked temp snapshot sentinel/orphan process, early-kill timeout mismatch, temp not cleaned; assert tests red then cleanup green | `tools/AgentsKit/tests/test_mcp_usage_cli.py` unit/fake-runner/process-group/POSIX PTY/windows-seam |
| P-mode/workspace | `--source`->`--source-dir`, `--target-root`, `--targets` relative/absolute resolved against repo; cache/stamp loaded from resolved `target_root`; repo≠target_root case passes `--repo <abs>` to report and asserts project scoping + stamp `roots["repo"]`; P-mode stamp missing required root flags fails fatal `CONFIG_UNVALIDATED`; relative `--db` tested one-shot/P-mode/watch; path escape/containment; workspace root/member sync fixture | Plant cache only in repo root while target_root differs, omitted child `--repo`, missing P-mode flags, relative `--db` wrong base, escape path; assert red | `tools/AgentsKit/tests/test_mcp_usage_cli.py` P-mode fixtures |
| Watch display/terminal/cadence | Injected tty/term/CI/clock/sleep/runner/signal + POSIX PTY: clear `\x1b[H\x1b[2J`, hide/show cursor on all exits (success/fatal/first fail/transient/SIGINT/SIGTERM/SIGHUP), EN/zh-CN header/STALE/error assertions + ASCII separator fallback, table redraw, transient STALE/restore, fatal/first-fail exit 2, Ctrl-C exit 130 + child/temp cleanup, SIGTERM 143 / SIGHUP 129 + cleanup, sleep-after-completion/no overlap, report > interval behavior, `--now` rejection, Windows fail-closed | Plant frozen time/overlap/missing cursor restore/wrong exit code/auto-degrade/unlocalized header/wrong priority; assert PTY/unit red then green | `tools/AgentsKit/tests/test_mcp_usage_cli.py` unit seams + POSIX PTY (skip `pty` unavailable but keep platform-seam tests) |
| Acceptance fixtures / real host | Automated acceptance uses temp repo + synthetic OpenCode-shape SQLite DB via `--db`; one-shot human/JSON and watch PTY use fixture; watch fixture row timestamps generated relative to real now (report has no clock seam) or fake runner seam; `./polyorch.sh mcp usage --repo "$TMP" --db "$DB" ...` front-door full-chain; temp repo missing-cache smoke; no repo/host mutation; optional real-host DB smoke runs when available and records explicit SKIP if not (not automated-gate requirement) | Plant live-DB dependency or ignored SKIP; assert automated test uses fixture only and real smoke skip is honest; assert no host DB access sentinel | `tools/AgentsKit/tests/test_mcp_usage_cli.py`; `scripts/agents/test_mcp_usage_cli.py`; implementation evidence record |
| Architecture boundaries | No `agents_kit` module imports `sqlite3`/report script; report standalone no `agents_kit` import; new execution-boundary sentinel tests prove `check`/`sync`/`init` never execute report or read host DB; no duplicate usage/watch/parser implementation in PolyOrch; no new top-level command tree; report not in `kit.lock`/drift; immutable template packaging resource test | Plant forbidden import/execution/duplicate parser/template drift and observe red; restore green; correct matrix wording to explicit sentinel tests | `tools/AgentsKit/tests/test_boundaries.py` (extended), `tools/AgentsKit/tests/test_packaging.py`, `tools/AgentsKit/tests/test_desired_parity.py`; PolyOrch source/forwarding test |
| PolyOrch thin forwarding/help/docs | `polyorch.sh -h` (header + help), `mcp -h`, `mcp usage -h`; `mcp_cli.py` forwards args/help/exit code; exec/signal transparency through `./polyorch.sh mcp usage --watch` PTY Ctrl-C -> 130, no traceback, cursor restored, child reaped; explicit `--repo` override via front door; missing/invalid helper fixed stderr + exit 1 even with `--json` and `-h`; helper predicate regular non-symlink + `POLYORCH_AGENTSKIT_DEV` documented trust override; no PATH lookup; `README.md`/`README_zh.md` mirrors; no-duplicate-parser scan (forbid `argparse`/`ArgumentParser`, flag parsing strings `--watch`/`--interval`/`--json`, ANSI `\x1b`, report invocation/cache path/table renderer tokens in `mcp_cli.py`) with planted forbidden fixture; gate test env scrub (temp HOME/XDG/repo/stub; excludes `PYTHONPATH`, `PYTHONHOME`, `POLYORCH_AGENTSKIT_DEV` unless override test, `CI`, `AGENTS_KIT_FORBID_DEV`, `OPENCODE_DB`, `TERM`, `AGENTS_KIT_*`); exact `gate-agents` command extended with `&& python3 scripts/agents/test_mcp_usage_cli.py`; upstream sync hint `agents-kit sync`, PolyOrch docs note `./polyorch.sh agents sync` | Plant wrong forward target/duplicate parser/missing mirror/missing helper exit/leaky env/wrong signal chain; assert red; gate runs isolated | `scripts/agents/test_mcp_usage_cli.py` wired into `scripts/check.sh` `gate-agents`; `scripts/agents/test_agents.py`; `polyorch.sh` |
| Packaged/installed CLI | Built/installed package exposes `agents-kit mcp usage -h` and command outside checkout; immutable template resource lookup for cache verification ignores `AGENTS_KIT_ASSETS` and works installed; target_root resolution; entry-point router includes usage; pyz/package smoke | Plant missing package module/template resource/help/wrong asset source; assert packaging test red | `tools/AgentsKit/tests/test_packaging.py` + release/pyz smoke |

**Test seam requirement:** AgentsKit CLI exposes deterministic internal seams for
clock, sleep, TTY/TERM/platform detection, report subprocess runner, signal
delivery, private temp dir, and cache/template paths (no hidden CLI test flags);
unit tests must not sleep 30s or require live host DB. PTY integration tests use
`pty` where available; platform-seam tests cover Windows fail-closed and Windows
one-shot process cleanup without a Windows host.

## Upstream Implementation Tasks (AgentsKit, `tools/AgentsKit`)

### Task 1: ADR/protocol amendment
- Record a new ADR (or formal ADR-0046 amendment) allowing the explicit
  `agents-kit mcp usage` action that invokes the standalone materialized report as
  a subprocess, while preserving ADR-0046 D-07 boundaries, no new top-level command
  tree, and no core sqlite/report import.
- Record report-cache integrity/confinement (`O_NOFOLLOW` fd + immutable bundled
  template + private verified copy), exact env allowlist, timeout formula/private
  temp cleanup/signal handling, stdout cap/stderr discard, P-mode cache-root +
  resolved `--repo` forwarding + path-resolution bases, watch POSIX-only scope, and
  unified schema-1 error protocol, strict `-h` pre-scan and strict `--lang`,
  separate report error/warning code-sync sets, Windows one-shot process-cleanup
  mechanism.
- Update `PROTOCOL.md` + `PROTOCOL.zh-CN.md`, ADR indexes, and boundary tests.

### Task 2: AgentsKit CLI `mcp usage`
- Add `usage` parser action under existing `mcp` with the full flag/default/help
  contract, EN/zh-CN help, raw-argv `-h`/`--json` pre-scan, strict `--lang`,
  P-mode/`--repo`/`--db`/`--lang` mapping and relative-path resolution.
- Ensure all `mcp usage` failures (including parser/validation errors and escaped
  dispatch errors) bypass generic dispatch legacy error wrapper and emit schema-1
  JSON envelope under `--json` or fixed localized human stderr; never raw argparse
  English/usage; freeze validation order.
- Implement cache/template integrity + confinement verification every invocation
  (`O_NOFOLLOW` same-fd hash, immutable bundled template ignoring
  `AGENTS_KIT_ASSETS`, stamp preflight confinement, verified private copy);
  private per-invocation temp dir 0700; closed exact env allowlist; `-I`,
  `shell=False`, `cwd=target_root`, `stdin`/`stderr` `DEVNULL`, stdout cap 16 MiB;
  argv validation and `--source`->`--source-dir` mapping; timeout formula
  effective+15s, timeout kill/reap/cleanup normalized transient `TIMEOUT`; POSIX
  process-group cleanup; Windows one-shot `CREATE_NEW_PROCESS_GROUP` +
  explicit `System32\taskkill.exe /T /F` fallback; single-flight/no overlap.
- Make `scripts/dev.py` signal/TTY transparent (POSIX exec-replace with `os.execve`;
  Windows signal forwarding/exit-status propagation) and stop inheriting host
  `PYTHONPATH`/`PYTHONHOME` when constructing AgentsKit child env.
- Implement watch loop with exact POSIX/Windows/TTY/TERM/CI/platform contract,
  main-screen ANSI redraw/cursor restore on SIGINT/SIGTERM/SIGHUP/fatal, localized
  header/STALE with ASCII separator fallback, sleep-after-completion, interval
  integer 5..86400, hybrid error classification, separate error/warning sync
  tables, unknown-warning pass-through.
- Keep report script/template unchanged unless a separately approved change is
  adjudicated.

### Task 3: Upstream tests
- Implement the full **Automated Test and Acceptance Matrix** in
  `tools/AgentsKit/tests/test_mcp_usage_cli.py` plus extensions to
  `tools/AgentsKit/tests/test_boundaries.py` (including real execution-boundary
  sentinel tests), `tests/test_packaging.py`, `tests/test_desired_parity.py`, and
  existing `tests/test_mcp_usage_report.py`.
- Cover per-surface help, raw-argv pre-scan, argparse/schema-1 envelopes,
  parser/validation/Windows fail-closed, one-shot protocol/localization/
  sanitization/size caps, P-mode `--repo`/target_root/`--db`/`--source` mapping,
  cache/stamp tamper/swap/AGENTS_KIT_ASSETS/symlink/escape, subprocess env/argv/
  timeout/temp-snapshot cleanup/orphan cleanup/Windows seam, watch unit+PTY/
  Ctrl-C/SIGTERM/SIGHUP/cadence, separate error & warning AST sync, synthetic
  SQLite acceptance fixtures, and explicit real-host SKIP handling.
- Observe every planted violation red before implementation and green after.

### Task 4: Upstream docs/commit
- Update EN + zh-CN docs (CLI reference, configuration/troubleshooting, ADR),
  CHANGELOG, and relevant plan/backlog notes; document help hierarchy, watch POSIX
  limitation/Windows one-shot, `--repo`/P-mode/`--db` path rules, `--lang` strict
  validation, cache/integrity/subprocess security boundary, error/warning i18n,
  and Windows one-shot cleanup.
- Run focused tests, `PYTHONPATH=. python3 -m agents_kit --repo . check --json`,
  and `python3 scripts/check-doc-links.py`.
- Commit locally only after separate authorization; push/pin bump/evidence remain
  separate authorization gates.

## PolyOrch Implementation Tasks (main repo)

### Task 5: Thin forwarder, help, docs
- Add thin `usage` action to `scripts/agents/mcp_cli.py`: fixed pinned submodule
  helper `tools/AgentsKit/scripts/dev.py --repo <resolved repo> mcp usage <args...>`
  via `sys.executable` argv `shell=False`; on POSIX exec-replace for signal/TTY
  transparency; helper predicate regular non-symlink path; honor only documented
  `POLYORCH_AGENTSKIT_DEV` dev/test trust override (document it now in PolyOrch
  docs); no PATH resolution of installed `agents-kit`; missing/invalid helper fixed
  stderr + exit 1 even with `--json`; allow explicit `--repo` override with relative
  path resolved against caller invocation cwd (preserve `INVOKED_PWD` for usage
  forwarding).
- Update `scripts/agents/mcp_cli.py` help (`mcp -h`) to list `usage` as forwarded,
  update both `polyorch.sh` header and help `mcp` lines, ensure `mcp usage -h`
  forwards upstream help; update `README.md` and `README_zh.md` command lists;
  document upstream sync hint `agents-kit sync` and repo-front-door equivalent
  `./polyorch.sh agents sync`; no translation/rewriting of upstream usage output.
- Keep `scripts/agents/mcp_cli.py` free of usage parsing, watch, table renderer,
  report invocation, cache path, or ANSI logic (concrete no-duplicate scan in Task
  6).

### Task 6: PolyOrch tests and acceptance
- Add `scripts/agents/test_mcp_usage_cli.py` wired into `scripts/check.sh`
  `gate-agents` by extending the existing command with
  `&& python3 scripts/agents/test_mcp_usage_cli.py`; cover help surfaces, raw-argv
  forwarding, helper predicate/missing-helper exit 1 even `--json`, `-h` missing
  helper, `POLYORCH_AGENTSKIT_DEV` override trust, explicit `--repo` temp-repo
  forwarding, full-chain PTY Ctrl-C through `./polyorch.sh mcp usage --watch`
  (130/no traceback/cursor restore/child reaped), no-duplicate-parser AST/source
  scan with planted forbidden fixture, README mirror, and minimal-env gate test
  (temp HOME/XDG/repo/stub; scrub `PYTHONPATH`, `PYTHONHOME`,
  `POLYORCH_AGENTSKIT_DEV` unless override test, `CI`, `AGENTS_KIT_FORBID_DEV`,
  `OPENCODE_DB`, `TERM`, `AGENTS_KIT_*`).
- Execute real-local acceptance steps from the matrix after implementation
  authorization: fixture one-shot human + `--json` through front door with
  `--repo "$TMP"` and `--db "$DB"`, fixture PTY watch, temp missing/tampered cache,
  optional real-host smoke with explicit SKIP, before/after canonical hashes and
  `git status`; record commands/exit codes/skips honestly.
- Run `python3 scripts/agents/agents-cli.py check`, `python3
  scripts/agents/test_agents.py`, `python3 scripts/agents/test_mcp_usage_cli.py`,
  relevant `scripts/check.sh` legs; full strict expected 38 legs with
  `agentskit-boundary` as the single expected red (submodule HEAD != recorded pin)
  until authorized AgentsKit push/pin bump; verify count after implementation.
- Record evidence only after implementation and authorized pin bump; no claim of
  end-to-end acceptance before matrix/tests/PTY smoke and gates pass.

## Acceptance Criteria

- Every row in the **Automated Test and Acceptance Matrix** has concrete automated
  tests at the named files, observed red->green negative proofs, exact run path,
  and honest skip handling; no untested/manual-only behavior accepted.
- All 24 rulings and required help surfaces/contents are implemented in AgentsKit
  upstream and exposed through PolyOrch thin forwarding; `-h` raw-argv precedence
  and explicit `--repo` override work; missing forwarder helper is exit 1 stderr
  even under `--json`.
- `./polyorch.sh mcp status` remains unchanged/fast; `mcp usage` is read-only,
  schema-1 compatible, privacy-safe, and uses only hash-verified materialized cache
  under resolved `target_root`, executed from a private verified copy; stamp/cache
  path escape/symlink/tamper fails closed with no execution.
- Invalid args/TTY/TERM/CI/platform/`--lang`/`--repo`, missing/tampered/
  symlink-escaped cache/stamp, malformed/oversized subprocess output, and
  CLI/report protocol failures produce fixed schema-1 JSON errors (under `--json`)
  or fixed localized human stderr with exit 2 (except documented PolyOrch
  missing-helper exit 1), no report execution on preflight failure, no raw report
  stderr leakage, and no legacy dispatch envelope.
- Watch meets exact TTY/ANSI/cursor/Ctrl-C 130/SIGTERM 143/SIGHUP 129/cadence/
  interval/sliding-window rules, uses exact fatal/transient/warning classification
  with source-synced error and warning sets, preserves stale last frame with error
  code (including normalized hard-timeout `TIMEOUT`), and fails closed on Windows.
- Subprocess hardening holds: `-I`, shell-free argv, exact env allowlist, exact
  timeout formula, private per-invocation temp dir cleanup on all exits/signals,
  process-tree kill/reap, stdout cap/stderr discard, single-flight watch, and
  private verified copy immune to cache swap/AGENTS_KIT_ASSETS override.
- Core boundary tests remain green: no core sqlite/report import; `check`/`sync`/
  `init` never execute report or read host DB; report standalone; no duplicate
  parser/watch/table/report logic in PolyOrch (source/AST scan), no new top-level
  command tree.
- No PolyOrch product facts, brand gates, or project-specific paths are added
  upstream; no daemon/OTel/NDJSON/real-time reader is added; no `mcp top` alias, no
  source fallback, no auto-sync, no `--json` watch mode.
- P-mode/workspace and `--db` fixture paths behave per contract (incl repo !=
  target_root child `--repo` and relative `--db` base); automated acceptance is
  deterministic with synthetic fixtures; optional real-host smoke is explicitly
  marked SKIP when unavailable.
- PolyOrch `README.md`/`README_zh.md` mirrors and AgentsKit EN/zh-CN docs/help stay
  consistent; doc-link/context-budget gates pass.

## Verification Commands (planned)

```bash
# Upstream AgentsKit focused tests and boundaries (cwd: tools/AgentsKit)
python3 -m unittest discover -s tests -p 'test_mcp_usage_cli.py'
python3 -m unittest discover -s tests -p 'test_mcp_usage_report.py'
python3 -m unittest tests.test_boundaries tests.test_desired_parity tests.test_packaging
PYTHONPATH=. python3 -m agents_kit --repo . check --json
python3 scripts/check-doc-links.py

# PolyOrch thin forwarding and governance gates (cwd: repo root)
python3 scripts/agents/test_mcp_usage_cli.py
python3 scripts/agents/agents-cli.py check
python3 scripts/agents/test_agents.py
bash scripts/check.sh gate-agents gate-mcp scripts-lint doc-links
bash scripts/check.sh --strict
# Expected before authorized AgentsKit push/pin bump: 37 ok / 1 fail
# (agentskit-boundary: submodule HEAD != recorded pin bff8b607...); verify count.
```

Real-local acceptance evidence (after implementation authorization, deterministic
fixture forms first; real host optional):
- Temp repo + synthetic SQLite fixture via front door
  `./polyorch.sh mcp usage --repo "$TMP" --db "$DB" --since 7d` human table and
  `--json` schema-1 check, record exit codes/output summary.
- POSIX PTY fixture run of
  `./polyorch.sh mcp usage --repo "$TMP" --db "$DB" --watch --interval 5` with
  synthetic fixture DB: header/redraw/STALE/Ctrl-C exit 130/cursor restore smoke.
- Temp-repo missing/tampered/symlink cache and missing-helper smoke: expected exit
  code/sync hint/zero writes.
- Optional real-host DB: run when local OpenCode DB exists and record actual
  result; if absent, record explicit `SKIP` (not accepted as automated-gate
  replacement).
- Before/after canonical `.agents/memorys` hashes and `git status`.

## Local Implementation Status (2026-12-30 local commits)

Implemented locally (upstream commit `2f4183e` + PolyOrch prerequisite
commit; no push/pin bump):

- Upstream AgentsKit: `agents_kit/services/mcp_usage.py`,
  `agents_kit/cli/{parser,dispatch}.py`, `agents_kit/i18n.py` EN/zh-CN catalog,
  `agents_kit/resources.py` immutable template read, `scripts/dev.py` exec/env
  hardening, ADR-0057 EN/zh-CN, CLI reference/recipes/PROTOCOL/CHANGELOG docs,
  and `tests/test_mcp_usage_cli.py` + boundary execution-sentinel coverage.
- PolyOrch: `scripts/agents/mcp_cli.py` thin exec forwarder/helper checks,
  `polyorch.sh` help/cwd preservation, `README.md`/`README_zh.md` mirrors,
  `scripts/agents/test_mcp_usage_cli.py`, and `scripts/check.sh` `gate-agents`
  wiring.

Verified locally (fresh runs):

- `python3 -m unittest tests.test_mcp_usage_cli tests.test_boundaries` (upstream):
  ok (33 tests).
- `python3 scripts/agents/test_mcp_usage_cli.py`: ok (6 tests, including
  full-chain PTY Ctrl-C 130/cursor restore and no-duplicate-parser scan).
- `python3 scripts/agents/test_agents.py`: ok (20 tests).
- `PYTHONPATH=. python3 -m agents_kit --repo . check --json`: ok=true,
  findings=0; `python3 scripts/check-doc-links.py` upstream ok.
- `bash scripts/check.sh --strict`: 37 ok / 1 expected fail
  (`agentskit-boundary`: submodule HEAD `f0ba2d38dc10` != recorded pin
  `bff8b607536d`); no other legacy gate failed.
- Upstream full suite `python3 scripts/run_tests.py --jobs 4`: 3 baseline
  environment failures only (`test_cli` git `worktree -z` unsupported by host
  git; `test_packs_adapters`/`test_upgrade` mode drift from local 0664/0775
  file modes vs expected 0644/0755); all new and related tests passed.

Not performed (separate authorization needed): upstream push, PolyOrch
pin/status/evidence updates, real-host OpenCode DB smoke (optional SKIP path).

## Open Items / Deferred Decisions

- Exact upstream ADR number or amendment wording (owner allocation; do not assume a
  reserved number).
- Exact final CLI error-code i18n catalog messages beyond the fixed protocol listed
  above (freeze during implementation; EN/zh-CN tests).
- Additional report flag pass-through (`--snapshot-mode`, bounds overrides,
  `--discover-db-via-opencode`) beyond first-slice `--db`/P-mode/`--lang` set.
- Terminal resize/width truncation details beyond fixed-width/encoding fallback;
  real Windows watch support (deferred; currently explicit fail-closed) and real
  Windows one-shot process-cleanup execution/CI evidence (seam-tested only).
- Future C path (lightweight incremental reader for true long-running top) and
  upstream multi-host/OTel adapters; `mcp top` name remains reserved for that future.
- Upstream push, PolyOrch pin bump, and evidence/status updates require separate
  explicit authorization.
