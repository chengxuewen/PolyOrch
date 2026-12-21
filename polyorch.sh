#!/usr/bin/env bash
# polyorch.sh -- governance front door (development tooling only).
# The product CLI is the Rust `polyorch` binary built from the workspace.
#
#   ./polyorch.sh agents <sub>   agent layer generator: sync | check | status
#   ./polyorch.sh mcp <sub>      MCP registry: status | pins | setup | sync | index
#   ./polyorch.sh check [legs]   local gate (single census: scripts/check.sh)
#   ./polyorch.sh ci [legs]      alias of check
#
# Exit codes: -h/--help -> 0, no args/unknown -> 2.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
cd "$ROOT"

usage() {
  cat <<'EOF'
usage: ./polyorch.sh <command> [args...]

commands:
  -h, --help          this help
  agents <sub>        agent layer generator: sync | check [--staged] | status
  mcp <sub>           MCP registry: status | pins | setup [--force] | sync | index
  check [legs...]     local governance/CI gate (single census: scripts/check.sh)
  ci [legs...]        alias of check
EOF
}

case "${1:-}" in
  '') usage >&2; exit 2 ;;
  -h|--help) usage; exit 0 ;;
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
  *)
    echo "polyorch.sh: unknown command: $1 (see --help)" >&2
    exit 2
    ;;
esac
