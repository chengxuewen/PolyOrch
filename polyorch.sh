#!/usr/bin/env bash
# polyorch.sh -- execution front door.
#
# Design: a handful of NON-pixi static commands are handled before any toolchain
# resolution (so agents/mcp/check/init work on a fresh machine or in a container
# with no pixi -- R2 native fallback). EVERYTHING ELSE is forwarded verbatim to
# the governance pixi workspace (.agents/pixi.toml); there is deliberately NO task
# table here, so adding a pixi task can never drift this file.
#
#   ./polyorch.sh <task> [args...]   ==   pixi run --manifest-path .agents/pixi.toml <task> [args...]
#
# Not source-able; use `source scripts/pixi.sh` to activate an interactive shell.
#
# Exit codes owned by THIS file: -h/--help -> 0, no args -> 2, pixi missing on a
# forwarded task with POLYORCH_TOOLCHAIN=pixi -> 127. Static commands own their
# own exit codes.

set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
cd "$ROOT"

usage() {
  cat <<'EOF'
usage: ./polyorch.sh <command> [args...]

static (no pixi needed):
  -h, --help          this help
  version             print the project version (from CMakeLists.txt; "dev" if absent)
  init                install git hooks + sync generated agent layers
  agents <sub>        agent layer generator: sync | check [--staged] | status (default status)
  mcp <sub>           MCP registry: status | pins | setup [--force] | sync | index (default status)
  check [legs...]     local gate (single census: scripts/check.sh)
  ci [legs...]        alias of check
  gate [args...]      legacy gate.sh (C1-C6 conventions + product suites)

forwarded (toolchain selected by POLYORCH_TOOLCHAIN: auto|pixi|native):
  <task> [args...]    auto: pixi if present else native (loud warning)
                      pixi: pixi run --manifest-path .agents/pixi.toml <task> (missing pixi -> 127)
                      native: run the argv directly on the system toolchain

env:
  POLYORCH_TOOLCHAIN   pixi | native | auto (default auto)
  examples:
  ./polyorch.sh agents sync
  ./polyorch.sh mcp status
  ./polyorch.sh ci --strict
  POLYORCH_TOOLCHAIN=native ./polyorch.sh bash tests/run.sh
EOF
}

# --- static commands: handled BEFORE pixi resolution ------------------------
case "${1:-}" in
  '') usage >&2; exit 2 ;;
  -h|--help) usage; exit 0 ;;
  version)
    if [ -f CMakeLists.txt ]; then
      v="$(sed -n 's/^project(PolyOrch VERSION \([^ )]*\).*/\1/p' CMakeLists.txt | head -1)"
      [ -n "$v" ] && { echo "$v"; exit 0; }
    fi
    echo "dev"; exit 0
    ;;
  init)
    shift
    for a in "$@"; do
      case "$a" in
        -h|--help) echo "usage: ./polyorch.sh init"; exit 0 ;;
        *) echo "init: unknown argument: $a" >&2; exit 2 ;;
      esac
    done
    bash scripts/install-hooks.sh
    python3 scripts/agents/agents-cli.py sync
    exit 0
    ;;
  agents)
    shift
    exec python3 scripts/agents/agents-cli.py "${@:-status}"
    ;;
  mcp)
    shift
    exec python3 scripts/agents/mcp_cli.py "${@:-status}"
    ;;
  check|ci)
    shift
    exec bash scripts/check.sh "$@"
    ;;
  gate)
    shift
    exec bash scripts/gate.sh "$@"
    ;;
esac

# --- forwarded: toolchain selection (auto+loud | forced) -------------------
# POLYORCH_TOOLCHAIN=pixi   -> require pixi (missing = exit 127); lock reproducibility
# POLYORCH_TOOLCHAIN=native -> run the argv directly (system toolchain; container/bare)
# unset (auto)              -> pixi if present, else native WITH a loud stderr warning
#                              (a silent toolchain switch would make gates unfalsifiable)
MODE="${POLYORCH_TOOLCHAIN:-auto}"
PIXI="$(command -v pixi 2>/dev/null || true)"
[ -z "$PIXI" ] && [ -x "$HOME/.pixi/bin/pixi" ] && PIXI="$HOME/.pixi/bin/pixi"

case "$MODE" in
  pixi)
    [ -n "$PIXI" ] || { echo "polyorch.sh: POLYORCH_TOOLCHAIN=pixi but pixi not found (provision: pixi install --manifest-path .agents/pixi.toml)" >&2; exit 127; }
    exec "$PIXI" run --manifest-path "$ROOT/.agents/pixi.toml" "$@"
    ;;
  native)
    exec "$@"
    ;;
  auto)
    if [ -n "$PIXI" ]; then
      exec "$PIXI" run --manifest-path "$ROOT/.agents/pixi.toml" "$@"
    fi
    echo "polyorch.sh: pixi not found; running via NATIVE toolchain (versions may differ from .agents/pixi.toml; set POLYORCH_TOOLCHAIN=pixi to require it)" >&2
    exec "$@"
    ;;
  *)
    echo "polyorch.sh: bad POLYORCH_TOOLCHAIN=$MODE (use pixi|native, or unset for auto)" >&2
    exit 2
    ;;
esac
