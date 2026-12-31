#!/usr/bin/env bash
# gate-context-budget.sh — delegates resident-context/document budgets and
# generated inventory freshness to upstream budget_lint (host numbers stay config data).
set -uo pipefail
source "$(dirname "$0")/lib/gate-protocol.sh"
gate_init
cd "$(dirname "$0")/.." || gate_fail "cannot cd to repo root"
if python3 scripts/agents/agents-cli.py check; then
    gate_ok "instructions/status/AGENTS/decisions/docs budgets and inventory valid (upstream budget_lint)"
else
    gate_fail "context budget or inventory validation failed"
fi
