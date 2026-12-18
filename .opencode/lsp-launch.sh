#!/usr/bin/env bash
# lsp-launch.sh -- resolve node from the governance pixi env (or PATH), then run init-lsp-wrap.mjs.
set -u
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
ROOT="$(cd "$DIR/.." && pwd -P)"

NODE="${NODE_BIN:-}"
if [ -z "$NODE" ] || [ ! -x "$NODE" ]; then
  for cand in "$ROOT/.agents/.pixi/envs/default/bin/node" \
              "$ROOT"/.agents/.pixi/envs/*/bin/node \
              "$ROOT"/.pixi/envs/*/bin/node; do
    [ -x "$cand" ] && NODE="$cand" && break
  done
fi
[ -n "$NODE" ] || NODE="$(command -v node 2>/dev/null || true)"
[ -n "$NODE" ] || { echo "lsp-launch: node not found (run ./polyorch.sh init)" >&2; exit 127; }

export PATH="$(dirname "$NODE"):$ROOT/.agents/.lsp-prefix/node_modules/.bin:$ROOT/.agents/.lsp-prefix/py/bin:$PATH"
exec "$NODE" "$DIR/init-lsp-wrap.mjs" "$@"
