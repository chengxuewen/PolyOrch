#!/usr/bin/env bash
# serena-launch.sh -- launch the serena LSP MCP server on the serena pixi env.
# Resolves the project root without relying on pixi shell parameter expansion.
set -u
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
ROOT="${POLYORCH_AGENT_ROOT:-${PIXI_PROJECT_ROOT:-$(cd "$DIR/../.." && pwd -P)}}"
exec serena start-mcp-server --transport stdio --context claude-code --language-backend LSP --project "$ROOT"
