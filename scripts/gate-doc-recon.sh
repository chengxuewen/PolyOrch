#!/usr/bin/env bash
set -uo pipefail
source "$(dirname "$0")/lib/gate-protocol.sh"
gate_init
cd "$(dirname "$0")/.." || gate_fail "cannot cd to repo root"
if ! python3 scripts/check-doc-recon.py --self-test; then gate_fail "doc-recon self-test failed"; fi
if ! python3 scripts/check-doc-recon.py; then gate_fail "stale normative copy found"; fi
gate_ok "no stale normative copies"
