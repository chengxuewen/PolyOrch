#!/usr/bin/env bash
# mcp-launch.sh -- host-neutral MCP launcher (agent toolchain home: scripts/agents).
#
# Resolves node without relying on the GUI host PATH (pixi env first, then PATH), then delegates to
# mcp-serve.mjs. The workspace root travels as POLYORCH_AGENT_ROOT so a parent shell can point the
# server at the workspace root.
set -u

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
ROOT="$(cd "$DIR/../.." && pwd -P)"
NAME="${1:-}"
[ -n "$NAME" ] || { echo "usage: mcp-launch.sh <server-name>" >&2; exit 2; }

NODE="${NODE_BIN:-}"
if [ -z "$NODE" ] || [ ! -x "$NODE" ]; then
    for cand in "$ROOT/.agents/.pixi/envs/default/bin/node" "$ROOT/.pixi/envs/default/bin/node" "$ROOT"/.agents/.pixi/envs/*/bin/node "$ROOT"/.pixi/envs/*/bin/node; do
        [ -x "$cand" ] && NODE="$cand" && break
    done
fi
if [ -z "$NODE" ] || [ ! -x "$NODE" ]; then
    NODE="$(command -v node 2>/dev/null || true)"
fi
[ -n "$NODE" ] || { echo "mcp-launch: node not found (run bootstrap)" >&2; exit 127; }

# Resolve pixi too (PATH first, then ~/.pixi/bin) and expose it so pixi-kind servers
# (serena) spawn: mcp-serve.mjs runs `pixi run <task>`, and the GUI host PATH has no pixi.
PIXI="${PIXI_BIN:-$(command -v pixi 2>/dev/null || true)}"
if [ -z "$PIXI" ] && [ -x "$HOME/.pixi/bin/pixi" ]; then PIXI="$HOME/.pixi/bin/pixi"; fi
PIXI_DIR="$(dirname "${PIXI:-/nonexistent}")"

# prepend node's dir, pixi's dir, AND the project-local npm bin so all three resolve
export PATH="$(dirname "$NODE"):$PIXI_DIR:$DIR/.npm-prefix/node_modules/.bin:$PATH"

export POLYORCH_AGENT_ROOT="$ROOT"
exec "$NODE" "$DIR/mcp-serve.mjs" --from "$DIR/mcp-servers.json" --name "$NAME"