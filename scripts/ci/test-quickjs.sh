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
for k in ("parser", "module_loader", "host_bridge"):
    assert r["corpus"][k] > 0, (k, r["corpus"])
for name in ("run.log", "compiler.txt", "report.json"):
    assert (out / name).is_file(), name
print("test-quickjs: sanitizer artifacts verified")
PY
# fail closed on empty seed / empty corpus files
: > "$T/empty-seed.bin"
mkdir -p "$T/empty-corpus/parser" "$T/empty-corpus/module_loader" "$T/empty-corpus/host_bridge"
: > "$T/empty-corpus/parser/empty.js"
set +e
"$T/ok/quickjs_fuzz" all 0 tests/fixtures/quickjs-corpus "$T/emptys" "$T/empty-seed.bin" >/dev/null 2>&1
es_rc=$?
"$T/ok/quickjs_fuzz" all 0 "$T/empty-corpus" "$T/emptyc" tests/negative/quickjs-cve-2025-46687-seed.bin >/dev/null 2>&1
ec_rc=$?
set -e
[ "$es_rc" -ne 0 ] || { echo "test-quickjs: empty CVE seed accepted" >&2; exit 1; }
[ "$ec_rc" -ne 0 ] || { echo "test-quickjs: empty corpus accepted" >&2; exit 1; }
echo "test-quickjs: empty seed/corpus rejected"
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
# unexpected compiler version must fail closed
FAKE_CC="$T/fake-cc"
printf '#!/usr/bin/env bash\necho "cc (Evil 1.0) 1.0"\nexit 1\n' > "$FAKE_CC"
chmod +x "$FAKE_CC"
set +e
POLYORCH_SANITIZER_CC="$FAKE_CC" POLYORCH_QUICKJS_SECURITY_OUT="$T/badcc" \
  bash scripts/ci/run-quickjs-security.sh > "$T/badcc.log" 2>&1
rc=$?
set -e
if [ "$rc" -eq 0 ]; then
  echo "test-quickjs: unexpected compiler version accepted" >&2
  exit 1
fi
grep -q "not in pinned allowlist" "$T/badcc.log" || { echo "test-quickjs: compiler pin failure message missing" >&2; exit 1; }
python3 -c 'import json,sys; r=json.load(open(sys.argv[1])); assert r["status"]=="failed" and "owner" in r' "$T/badcc/escalation.json" || exit 1
python3 - "$T/badcc/escalation.json" <<'PY' || exit 1
import json, pathlib, sys
r = json.loads(pathlib.Path(sys.argv[1]).read_text())
for a in r["artifacts"]:
    if a.endswith("crashes"):
        assert pathlib.Path(a).is_dir(), a
    else:
        assert pathlib.Path(a).is_file(), a
PY
echo "test-quickjs: compiler pin mismatch rejected"
# planted UB must fail under the pinned sanitizer flags (UBSan recover off)
cat > "$T/ub.c" <<'C'
int main(void) { int x = 1; return x << 40; }
C
SAN_FLAGS_STR="$(python3 -c 'import json; print(json.load(open("scripts/ci/pins.json"))["sanitizer"]["flags"])')"
read -r -a SAN_FLAGS <<< "$SAN_FLAGS_STR"
set +e
UBSAN_OPTIONS="halt_on_error=1:print_stacktrace=1" "${POLYORCH_SANITIZER_CC:-cc}" -std=gnu11 "${SAN_FLAGS[@]}" "$T/ub.c" -o "$T/ub" >/dev/null 2>&1
if [ $? -eq 0 ]; then
  "$T/ub" >/dev/null 2>&1
  ub_rc=$?
else
  ub_rc=1
fi
set -e
if [ "$ub_rc" -eq 0 ]; then
  echo "test-quickjs: UBSan recover mode allowed undefined behavior to pass" >&2
  exit 1
fi
echo "test-quickjs: planted UB fails closed"
echo "test-quickjs: PASS"
