#!/usr/bin/env bash
# run-quickjs-security.sh -- T0A-4 QuickJS regression + ASan/UBSan bounded fuzz lane.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
cd "$ROOT" || exit 2
OUT="${POLYORCH_QUICKJS_SECURITY_OUT:-$ROOT/target/quickjs-security}"
mkdir -p "$OUT/report" "$OUT/crashes" || exit 2
CC_BIN="${POLYORCH_SANITIZER_CC:-cc}"
SECONDS_RUN="${POLYORCH_FUZZ_SECONDS:-2}"
SAN_FLAGS_STR="$(python3 -c 'import json; print(json.load(open("scripts/ci/pins.json"))["sanitizer"]["flags"])')"
read -r -a SAN_FLAGS <<< "$SAN_FLAGS_STR"
QJS_VERSION="$(cat vendor/quickjs/VERSION)"
FLAGS=(-std=gnu11 -g "${SAN_FLAGS[@]}" -D_GNU_SOURCE -DCONFIG_VERSION="\"$QJS_VERSION\"" -I vendor/quickjs)
export UBSAN_OPTIONS="halt_on_error=1:print_stacktrace=1"
export ASAN_OPTIONS="abort_on_error=1:detect_leaks=0"

"$CC_BIN" --version 2>/dev/null | head -1 > "$OUT/compiler.txt" || true
echo "quickjs-security: compiler=$(cat "$OUT/compiler.txt") seconds=$SECONDS_RUN out=$OUT"

compiler_ok=0
if python3 "$ROOT/scripts/ci/check-sanitizer-compiler.py" "$OUT/compiler.txt"; then
  compiler_ok=1
fi
if [ "$compiler_ok" -ne 1 ]; then
  echo "quickjs-security: sanitizer compiler not in pinned allowlist (see scripts/ci/pins.json)" >&2
  rc=124
elif [ "${POLYORCH_FUZZ_INJECT_FAILURE:-0}" = "1" ]; then
  echo "quickjs-security: injected failure (test hook)" >&2
  rc=123
else
  rc=0
  if ! "$CC_BIN" "${FLAGS[@]}" \
      vendor/quickjs/quickjs.c vendor/quickjs/dtoa.c vendor/quickjs/libregexp.c \
      vendor/quickjs/libunicode.c vendor/quickjs/cutils.c \
      crates/polyorch-script/csrc/polyorch_qjs.c \
      crates/polyorch-script/fuzz/quickjs_fuzz.c -lm -o "$OUT/quickjs_fuzz" \
      > "$OUT/build.log" 2>&1; then
    echo "quickjs-security: sanitizer build failed (see $OUT/build.log)" >&2
    rc=1
  else
    "$OUT/quickjs_fuzz" all "$SECONDS_RUN" tests/fixtures/quickjs-corpus "$OUT" \
      tests/negative/quickjs-cve-2025-46687-seed.bin > "$OUT/run.log" 2>&1
    rc=$?
  fi
fi

if [ "$rc" -eq 0 ]; then
  # fail closed on missing/incomplete report
  if [ ! -f "$OUT/report.json" ]; then
    echo "quickjs-security: report.json missing after fuzz run" >&2
    rc=3
  elif ! python3 - "$OUT/report.json" "$QJS_VERSION" <<'PY'
import json, sys
r = json.load(open(sys.argv[1]))
assert r["engineVersion"] == sys.argv[2], r
assert r["cveSeed"] is True, r
for k in ("parser", "module_loader", "host_bridge"):
    assert r["corpus"][k] > 0, r
PY
  then
    echo "quickjs-security: report incomplete (corpus/cveSeed/version)" >&2
    rc=4
  fi
fi
if [ "$rc" -ne 0 ]; then
  python3 - "$OUT" "$rc" <<'PY'
import datetime, json, pathlib, sys
out = pathlib.Path(sys.argv[1])
rc = int(sys.argv[2])
candidates = [out / "report.json", out / "run.log", out / "build.log",
              out / "compiler.txt", out / "escalation.json"]
artifacts = [str(p) for p in candidates if p.exists()]
artifacts.append(str(out / "crashes"))
record = {
    "owner": "PolyOrch maintainer (named QuickJS security owner)",
    "gate": "security",
    "status": "failed",
    "exitCode": rc,
    "engine": "quickjs-" + pathlib.Path("vendor/quickjs/VERSION").read_text().strip(),
    "timestamp": datetime.datetime.utcnow().replace(microsecond=0).isoformat() + "Z",
    "artifacts": artifacts,
    "triage": "blocks gate unless an explicit user ruling records triage",
}
(out / "escalation.json").write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
PY
  echo "quickjs-security: FAILED; escalation record written to $OUT/escalation.json" >&2
  exit 1
fi
echo "quickjs-security: PASS"
cat "$OUT/report.json"
exit 0
