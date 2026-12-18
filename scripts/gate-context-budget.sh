#!/usr/bin/env bash
set -uo pipefail
source "$(dirname "$0")/lib/gate-protocol.sh"
gate_init
cd "$(dirname "$0")/.." || gate_fail "cannot cd to repo root"
if ! python3 scripts/context-budget-check.py --self-test; then
    gate_fail "context-budget self-test failed"
fi
if ! python3 scripts/context-budget-check.py; then
    gate_fail "context-budget validation failed"
fi
gate_ok "instructions<=64KiB, status<8KiB, AGENTS<=16KiB, decisions chunks/index fresh, doc caps and inventory valid"
