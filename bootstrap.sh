#!/usr/bin/env bash
# bootstrap.sh -- one-time, idempotent dev setup. Independent process (never sourced).
#
# Stages:
#   1. pixi governance env (.agents/pixi.toml): install if pixi exists, else provision
#      via scripts/pixi-init.sh (opt out with POLYORCH_BOOTSTRAP_INSTALL_PIXI=0); never
#      blocks on native tools.
#   2. git hooks: install pre-commit / commit-msg.
#   3. agent layers: agents-cli.py sync (pure python).
#   4. verification hints (check / mcp setup / status).
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")" || exit 1
ROOT="$PWD"

usage() {
  cat <<'EOF'
usage: ./bootstrap.sh [-h|--help]
env:
  POLYORCH_BOOTSTRAP_INSTALL_PIXI=0   do not auto-provision pixi when absent
EOF
}

case "${1:-}" in
  -h|--help) usage; exit 0 ;;
  '') ;;
  *) echo "bootstrap: unknown argument: $1" >&2; exit 2 ;;
esac

warn() { echo "[bootstrap] WARN: $*" >&2; }

pixi_bin() {
  local p
  p="$(command -v pixi 2>/dev/null || true)"
  [ -z "$p" ] && [ -x "$HOME/.pixi/bin/pixi" ] && p="$HOME/.pixi/bin/pixi"
  printf '%s' "$p"
}

# 1. pixi / governance environment ------------------------------------------
PIXI="$(pixi_bin)"
MANIFEST="$ROOT/.agents/pixi.toml"
if [ -n "$PIXI" ]; then
  if [ -f "$MANIFEST" ]; then
    echo "[bootstrap] 1/4 pixi install (governance env)"
    "$PIXI" install --manifest-path "$MANIFEST" -e default -e serena || warn "pixi install failed; continuing in native mode"
  else
    echo "[bootstrap] 1/4 pixi present, $MANIFEST missing -- native mode"
  fi
else
  if [ -f "$MANIFEST" ] && [ "${POLYORCH_BOOTSTRAP_INSTALL_PIXI:-1}" = "1" ]; then
    echo "[bootstrap] 1/4 pixi absent -- provisioning via scripts/pixi-init.sh"
    bash scripts/pixi-init.sh --manifest-path "$MANIFEST" || warn "pixi provisioning failed; staying in native mode"
    PIXI="$(pixi_bin)"
  else
    echo "[bootstrap] 1/4 pixi absent -- native mode"
  fi
fi

# 2. git hooks ---------------------------------------------------------------
if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  echo "[bootstrap] 2/4 install git hooks"
  bash scripts/install-hooks.sh || warn "git hook install failed"
fi

# 3. agent layers (advisory) -------------------------------------------------
echo "[bootstrap] 3/4 agent layers (agents sync)"
python3 scripts/agents/agents-cli.py sync || warn "agents sync failed; run: ./polyorch.sh agents sync"

# 4. verification hints ------------------------------------------------------
echo "[bootstrap] 4/4 verify:"
echo "    ./polyorch.sh check --strict      # governance gate"
echo "    ./polyorch.sh mcp setup && ./polyorch.sh mcp status   # provision/check MCP servers"
echo "    ./polyorch.sh agents status       # generated-layer state"
if [ -n "$PIXI" ] && [ -f "$MANIFEST" ]; then
  echo "    $PIXI run --manifest-path $MANIFEST -- bash scripts/check.sh --strict"
else
  echo "    bash scripts/check.sh --strict (native fallback)"
fi
echo "[bootstrap] done. Daily entry: ./polyorch.sh   (activate a shell: source scripts/pixi.sh)"
