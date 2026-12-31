#!/usr/bin/env bash
# gate-memory-digest.sh — delegates polyorch-memory digest freshness to upstream
# repo_templates drift checking (the digest marker is rendered from the
# decisions ledger + chunk archive template by AgentsKit sync/check).
set -uo pipefail
source "$(dirname "$0")/lib/gate-protocol.sh"
gate_init
cd "$(dirname "$0")/.." || gate_fail "cannot cd to repo root"
if python3 scripts/agents/agents-cli.py check; then
    gate_ok "memory digest marker tracks the decisions ledger (upstream repo_templates)"
else
    gate_fail "memory digest marker or template drift"
fi
