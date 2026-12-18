#!/usr/bin/env bash
# Minimal C0 negative/positive self-tests for the tri-state gate protocol.
set -uo pipefail
source "$(dirname "$0")/lib/gate-protocol.sh"
source "$(dirname "$0")/lib/gate-runner.sh"
gate_init
cd "$(dirname "$0")/.." || gate_fail "cannot cd to repo root"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-selftest.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
FAILS=0; CHECKS=0
run_case() { # name expected_rc fixture_func
  local name="$1" want="$2" fn="$3"
  CHECKS=$((CHECKS + 1))
  gate_runner_init 0 "$WORK/results.tsv" "$WORK" ""
  if gate_runner_run_leg "$name" required "" "$fn" >/dev/null 2>&1; then got=0; else got=1; fi
  if [ "$got" != "$want" ]; then echo "selftest FAIL $name: got=$got want=$want"; FAILS=$((FAILS + 1)); fi
}
fixture_ok() { gate_init; gate_ok "fixture ok"; }
fixture_fail() { gate_init; gate_fail "planted fail"; }
fixture_missing() { :; }
fixture_badexit() { gate_init; gate_fail "fail but exits zero"; exit 0; }
run_case "ok" 0 fixture_ok
run_case "fail" 1 fixture_fail
run_case "missing-result" 1 fixture_missing
run_case "fail-rc-zero" 1 fixture_badexit
if [ "$FAILS" -ne 0 ]; then gate_fail "$FAILS of $CHECKS selftest checks failed"; fi
gate_ok "$CHECKS tri-state protocol checks passed"
