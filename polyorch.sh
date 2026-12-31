#!/usr/bin/env bash
# polyorch.sh -- repository front door (development tooling only).
# Product CLI is the Rust `polyorch` binary built from the workspace.
#
#   ./polyorch.sh cli [args...]  self-host/example product CLI from repo root
#   ./polyorch.sh tui [args...]  self-host/example full-screen TUI from repo root
#   ./polyorch.sh agents <sub>   agent layer generator: sync [--fetch] | check | status
#   ./polyorch.sh mcp <sub>      MCP lifecycle (forwarded to AgentsKit): list|status|pins|setup|sync|index|usage|enable|disable
#   ./polyorch.sh check [legs]   local gate (single census: scripts/check.sh)
#   ./polyorch.sh ci [legs]      alias of check
#
# Exit codes: -h/--help -> 0, no args/unknown -> 2. cli/tui propagate product
# exit codes; missing product binary -> 1.
set -euo pipefail
INVOKED_PWD="$(pwd -P)"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
cd "$ROOT"

usage() {
  cat <<'USAGE_EOF'
usage: ./polyorch.sh <command> [args...]

commands:
  -h, --help          this help
  cli [args...]       run product CLI against repo-root dogfood config
  tui [args...]       run full-screen TUI (or --plain line mode) on repo-root config
  agents <sub>        agent layer generator: sync [--fetch] | check [--staged] | status
  mcp <sub>           MCP lifecycle: list | status | pins | setup [--force] | sync [--force] | index | usage | enable <name> | disable <name>
  check [legs...]     local governance/CI gate (single census: scripts/check.sh)
  ci [legs...]        alias of check

agents sync auto-initializes the tools/AgentsKit submodule when missing; read-only
agents commands fail closed offline with a bootstrap hint. --fetch is accepted only
on agents sync and forces the pinned submodule update. MCP commands are thin
forwarders to the pinned AgentsKit helper: read commands fail closed offline; write
commands (setup/sync/index/enable/disable) accept --fetch (stripped) to force the
pinned submodule update; unknown subcommands exit 2.

cli/tui run from the repository root, discover polyorch.toml or accept
--manifest <path>; tui also accepts a positional manifest file or directory
path (relative to the repository root or absolute). Binary lookup:
POLYORCH_BIN, then target/debug/polyorch, then target/release/polyorch.
USAGE_EOF
}

cli_usage() {
  cat <<'CLI_EOF'
usage: ./polyorch.sh cli [polyorch args...]

Run the product `polyorch` CLI from the repository root. With no --manifest,
workspace discovery uses the repo-root dogfood polyorch.toml; pass
--manifest examples/tutorial/polyorch.toml for the tutorial workspace.

examples:
  ./polyorch.sh cli list --json
  ./polyorch.sh cli plan target:self --json
  ./polyorch.sh cli build target:self
  ./polyorch.sh cli --manifest examples/tutorial/polyorch.toml list --json
  ./polyorch.sh cli -h

Binary lookup: POLYORCH_BIN, target/debug/polyorch, target/release/polyorch.
CLI_EOF
}

tui_usage() {
  cat <<'TUI_EOF'
usage: ./polyorch.sh tui [polyorch args...]

Run the thin `polyorch tui` frontend from the repository root against the
repo-root dogfood polyorch.toml (or an explicit --manifest / positional
manifest file or directory path). On an interactive
TTY with execution gates passing it opens the full-screen interactive
ratatui/crossterm alternate-screen UI:
- Layout: IDE four-pane shell (Workspace and Files sidebar, Main
  Details/preview/edit, Logs below Main) when width >= 100 and body height >= 18;
  otherwise Compact/Stacked/Single fallback with four focusable views Workspace,
  Files (full body), Main, Logs; footer Files/Back toggles full-body Files.
  Tab/BackTab cycle visible panes; z toggles pane zoom; h folds or expands the
  focused tool pane; clicking pane title buttons or collapsed stubs also
  folds/zooms; collapsing both Workspace and Files leaves a one-column W/F rail
  to restore them; Main is never collapsed.
- Workspace Outline combines Targets (N), Tasks (M), Environments (N),
  Dependencies (N), and Execution (N) with expandable Needs and Used by
  references; j/k select, Enter jumps/expands, target keys b/t/p/r/c, task r
  runs, / filters, F5/Ctrl-R refreshes. Expanded targets show a default-collapsed
  Actions group; config nodes are read-only and details show provider, manifest,
  lockfile, prefix, active marker, and tool hints.
- Files: j/k select, Enter preview or toggle, double-click a file row to
  preview it in Main (never launches external tools), Right/Left expand/collapse,
  n new file, N new folder, F2 rename, Delete delete, e edit, a Show all,
  / filter. default-visible dot directories such as .git/.polyorch/.pixi stay
  view-only and [ro] marks protected/read-only files. Edits are memory-only until
  Ctrl-S; new files are drafts until first exclusive save; existing files keep
  LF/CRLF and final newline, reject binary/non-UTF-8/oversized/mixed-EOL, and
  refuse save over external changes.
- Edit gate: Ctrl-E toggles editing (default off); --dry-run and --frozen lock
  editing off; --locked still allows the edit toggle. Main w toggles preview
  wrap, e edits the previewed file, Esc returns to the last navigator. The
  Details action bar mirrors target/task actions; the Logs action bar includes
  Clear l, Follow f, Wrap w, Top g, Bottom G; Logs scroll with
  j/k/PgUp/PgDn/Home/End; x/Ctrl-C cancels.
- --env <binding-id> selects a declared [env.*] binding for the invocation
  (execution, doctor, and TUI display); unknown ids exit 2.
- Mouse: click visible panes/rows and expander glyphs, wheel hovered panes,
  scrollbar thumb drag, track click, clickable footer hints, and confirm
  buttons. --no-mouse disables capture for keyboard-only use; mouse capture
  intercepts terminal selection, so use --no-mouse or the terminal bypass
  modifier (Shift/Option) for copy-paste/clipboard selection.
- Action Palette: Ctrl-P or : opens a filterable context-aware action list;
  Enter runs, Esc closes, clean requires confirmation; there is no quit
  action. q quits after reaping; Ctrl-Z suspends outside Edit; ? shows
  Keybindings help.
- --no-color or non-empty NO_COLOR disables colors; --plain, non-TTY/CI/TERM
  unavailable/dumb/--dry-run keep the line-oriented snapshot/REPL fallback.
- Footer mouse labels: mouse:on, mouse:off (--no-mouse), mouse:unavailable
  (keys).
- Notes: Ctrl-E edit toggle; Show all a; protected state directories stay
  read-only; --dry-run/--frozen lock editing; selected local file contents stay
  memory-only and are never recorded.

examples:
  ./polyorch.sh tui
  ./polyorch.sh tui examples/tutorial
  ./polyorch.sh tui /abs/path/to/polyorch.toml
  ./polyorch.sh tui --manifest examples/tutorial/polyorch.toml
  ./polyorch.sh tui --plain --manifest examples/tutorial/polyorch.toml
  ./polyorch.sh tui --env dev
  ./polyorch.sh tui -h

The product binary owns execution gates and terminal restore; Ctrl-C cancels
an active run (idle Ctrl-C exits 0), q quits after reaping, and external
signals/panics restore the terminal. --plain, --no-mouse and --no-color are
never forwarded to children.
Binary lookup: POLYORCH_BIN, target/debug/polyorch, target/release/polyorch.
TUI_EOF
}

prepare_product_path() {
  if [ -d "$HOME/.cargo/bin" ]; then
    PATH="$HOME/.cargo/bin:$PATH"
    export PATH
  fi
}

resolve_product_bin() {
  if [ -n "${POLYORCH_BIN:-}" ]; then
    if [ ! -x "$POLYORCH_BIN" ]; then
      echo "polyorch.sh: POLYORCH_BIN is not executable: $POLYORCH_BIN" >&2
      echo "polyorch.sh: run ./bootstrap.sh or set POLYORCH_BIN to a built polyorch binary" >&2
      return 1
    fi
    printf '%s\n' "$POLYORCH_BIN"
    return 0
  fi
  if [ -x "$ROOT/target/debug/polyorch" ]; then
    printf '%s\n' "$ROOT/target/debug/polyorch"
    return 0
  fi
  if [ -x "$ROOT/target/release/polyorch" ]; then
    printf '%s\n' "$ROOT/target/release/polyorch"
    return 0
  fi
  echo "polyorch.sh: polyorch binary not found" >&2
  echo "polyorch.sh: run ./bootstrap.sh (or set POLYORCH_BIN=/path/to/polyorch)" >&2
  return 1
}

case "${1:-}" in
  '') usage >&2; exit 2 ;;
  -h|--help) usage; exit 0 ;;
  cli)
    shift
    case "${1:-}" in
      -h|--help) cli_usage; exit 0 ;;
    esac
    bin="$(resolve_product_bin)" || exit 1
    prepare_product_path
    exec "$bin" "$@"
    ;;
  tui)
    shift
    case "${1:-}" in
      -h|--help) tui_usage; exit 0 ;;
    esac
    bin="$(resolve_product_bin)" || exit 1
    prepare_product_path
    args=("$@")
    for ((i = 0; i < ${#args[@]}; i++)); do
      case "${args[$i]}" in
        --manifest|--platform|--env|--source|--jobs|--event-schema-version|--diagnostics-format|--test-report|--from|--to|--mode|--exclude)
          ((i += 1)); continue ;;
        --*) continue ;;
        *)
          if [[ "${args[$i]}" != /* && -e "$INVOKED_PWD/${args[$i]}" ]]; then
            args[$i]="$INVOKED_PWD/${args[$i]}"
          fi
          break ;;
      esac
    done
    exec "$bin" tui "${args[@]}"
    ;;
  agents)
    shift
    exec python3 scripts/agents/agents-cli.py "${@:-status}"
    ;;
  mcp)
    shift
    POLYORCH_INVOKED_PWD="$INVOKED_PWD" exec python3 scripts/agents/agents-cli.py mcp "${@:-status}"
    ;;
  check|ci)
    shift
    exec bash scripts/check.sh "$@"
    ;;
  *)
    echo "polyorch.sh: unknown command: $1 (see --help)" >&2
    exit 2
    ;;
esac
