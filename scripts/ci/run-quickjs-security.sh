#!/usr/bin/env bash
# run-quickjs-security.sh -- T0A-4 QuickJS regression + ASan/UBSan bounded fuzz lane.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
cd "$ROOT" || exit 2
OUT="${POLYORCH_QUICKJS_SECURITY_OUT:-$ROOT/target/quickjs-security}"
mkdir -p "$OUT/report" "$OUT/crashes" || exit 2
CC_BIN="${POLYORCH_SANITIZER_CC:-cc}"
SECONDS_RUN="${POLYORCH_FUZZ_SECONDS:-2}"
FLAGS=(-std=gnu11 -g -O1 -fsanitize=address,undefined -fno-omit-frame-pointer -fwrapv
       -D_GNU_SOURCE -DCONFIG_VERSION='"2026-06-04"' -I vendor/quickjs)

"$CC_BIN" --version 2>/dev/null | head -1 > "$OUT/compiler.txt" || true
echo "quickjs-security: compiler=$(cat "$OUT/compiler.txt") seconds=$SECONDS_RUN out=$OUT"

rc=0
if [ "${POLYORCH_FUZZ_INJECT_FAILURE:-0}" = "1" ]; then
  echo "quickjs-security: injected failure (test hook)" >&2
  rc=123
else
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

if [ "$rc" -ne 0 ]; then
  python3 - "$OUT" "$rc" <<'PY'
import datetime, json, pathlib, sys
out = pathlib.Path(sys.argv[1])
rc = int(sys.argv[2])
record = {
    "owner": "PolyOrch maintainer (named QuickJS security owner)",
    "gate": "security",
    "status": "failed",
    "exitCode": rc,
    "engine": "quickjs-2026-06-04",
    "timestamp": datetime.datetime.utcnow().replace(microsecond=0).isoformat() + "Z",
    "artifacts": [
        str(out / "report" / "report.json"),
        str(out / "run.log"),
        str(out / "build.log"),
        str(out / "crashes"),
    ],
    "triage": "blocks gate unless an explicit user ruling records triage",
}
(out / "escalation.json").write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
PY
  echo "quickjs-security: FAILED; escalation record written to $OUT/escalation.json" >&2
  exit 1
fi
echo "quickjs-security: PASS"
cat "$OUT/report.json" 2>/dev/null || true
exit 0
