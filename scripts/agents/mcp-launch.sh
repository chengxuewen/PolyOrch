#!/usr/bin/env bash
# mcp-launch.sh -- host-neutral MCP launcher (agent toolchain home: scripts/agents).
#
# Resolves node/pixi without relying on the GUI host PATH, then delegates to
# mcp-serve.mjs. Only the memory server accepts the explicit probe channel
# `--probe-mode --probe-root <dir>`; unknown arguments are rejected.
set -u

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
ROOT="$(cd "$DIR/../.." && pwd -P)"
NAME="${1:-}"
[ -n "$NAME" ] || { echo "usage: mcp-launch.sh <server-name> [--probe-mode --probe-root <dir>]" >&2; exit 2; }
shift

PROBE_MODE=0
PROBE_ROOT=""
while [ "$#" -gt 0 ]; do
    case "$1" in
        --probe-mode)
            [ "$NAME" = "local-memory-basic-memory" ] || {
                echo "mcp-launch: --probe-mode is only supported for local-memory-basic-memory" >&2
                exit 2
            }
            PROBE_MODE=1
            shift
            ;;
        --probe-root)
            [ "$#" -ge 2 ] || { echo "mcp-launch: --probe-root requires <dir>" >&2; exit 2; }
            PROBE_ROOT="$2"
            shift 2
            ;;
        *)
            echo "mcp-launch: unknown argument: $1" >&2
            exit 2
            ;;
    esac
done
EXTRA=()
if [ "$PROBE_MODE" = "1" ] || [ -n "$PROBE_ROOT" ]; then
    [ "$PROBE_MODE" = "1" ] && [ -n "$PROBE_ROOT" ] || {
        echo "mcp-launch: --probe-mode and --probe-root must be used together" >&2
        exit 2
    }
    EXTRA+=("--probe-mode" "--probe-root" "$PROBE_ROOT")
fi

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

PIXI="${PIXI_BIN:-$(command -v pixi 2>/dev/null || true)}"
if [ -z "$PIXI" ] && [ -x "$HOME/.pixi/bin/pixi" ]; then PIXI="$HOME/.pixi/bin/pixi"; fi
PIXI_DIR="$(dirname "${PIXI:-/nonexistent}")"
if [ -n "$PIXI" ] && [ -x "$PIXI" ]; then export PIXI_BIN="$PIXI"; fi

export PATH="$(dirname "$NODE"):$PIXI_DIR:$DIR/.npm-prefix/node_modules/.bin:$PATH"
export POLYORCH_AGENT_ROOT="$ROOT"
exec "$NODE" "$DIR/mcp-serve.mjs" --from "$DIR/mcp-servers.json" --name "$NAME" "${EXTRA[@]}"
