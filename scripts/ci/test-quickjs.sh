#!/usr/bin/env bash
# test-quickjs.sh -- T0A-4 self-tests: digest checks, sanitizer run, escalation record.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
cd "$ROOT" || exit 2
python3 scripts/ci/check-quickjs.py --self-test || exit 1
python3 scripts/ci/check-quickjs.py || exit 1
T="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-qjs-test.XXXXXX")"
trap 'rm -rf "$T"' EXIT
POLYORCH_QUICKJS_SECURITY_OUT="$T/ok" POLYORCH_FUZZ_SECONDS=0.2 \
  bash scripts/ci/run-quickjs-security.sh > "$T/ok.log" 2>&1 || {
  echo "test-quickjs: sanitizer lane failed"; cat "$T/ok.log"; exit 1; }
python3 - "$T/ok" <<'PY' || exit 1
import json, pathlib, sys
out = pathlib.Path(sys.argv[1])
assert (out / "compiler.txt").is_file()
r = json.loads((out / "report.json").read_text())
assert r["engineVersion"] == "2026-06-04" and r["cveSeed"] is True
assert (out / "run.log").is_file()
print("test-quickjs: sanitizer artifacts verified")
PY
set +e
POLYORCH_QUICKJS_SECURITY_OUT="$T/fail" POLYORCH_FUZZ_INJECT_FAILURE=1 \
  bash scripts/ci/run-quickjs-security.sh > "$T/fail.log" 2>&1
rc=$?
set -e
if [ "$rc" -eq 0 ]; then
  echo "test-quickjs: injected failure did not fail the gate" >&2
  exit 1
fi
python3 - "$T/fail/escalation.json" <<'PY' || exit 1
import json, pathlib, sys
p = pathlib.Path(sys.argv[1])
assert p.is_file(), "escalation record missing"
r = json.loads(p.read_text())
for key in ("owner", "gate", "exitCode", "artifacts", "triage", "timestamp"):
    assert key in r, key
assert r["gate"] == "security" and r["status"] == "failed"
print("test-quickjs: escalation record verified")
PY
echo "test-quickjs: PASS"
