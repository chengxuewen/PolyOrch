#!/usr/bin/env bash
# gate-protocol.sh -- D235 explicit tri-state gate result protocol.
#
# Leg side: source this file, call gate_init once, and end with exactly one
#   gate_ok / gate_skip / gate_fail.  A leg that exits without reporting is
#   turned into fail by the EXIT trap (missing result never counts as ok).
#
# Parent side: gate_validate_result <file> validates the structured result
#   file and sets VG_STATUS / VG_REASON / VG_FIX, or VG_ERROR on malformed
#   or missing output.  Child stdout is never parsed for status.
#
# Result file contract ($POLYORCH_GATE_RESULT):
#   status=ok|skip|fail
#   reason=<single line>            (required for skip and fail)
#   fix=<single line>               (required for skip)
# Exit status: 0 for ok/skip, 1 for fail.  The parent rejects any mismatch
# between the reported status and the process exit code.

gate_init() {
  GATE_LEG="${GATE_LEG:-$(basename "${0:-gate}" .sh)}"
  GATE_RESULT_DONE=0
  trap 'gate_on_exit $?' EXIT
}

gate_on_exit() {
  local rc="${1:-1}"
  if [ "${GATE_RESULT_DONE:-0}" = "1" ]; then
    return 0
  fi
  GATE_RESULT_DONE=1
  gate_store fail "exited without explicit gate result (rc=${rc})" ""
  printf 'FAIL %s: exited without explicit gate result (rc=%s)\n' "$GATE_LEG" "$rc" >&2
  exit 1
}

gate_clean() {
  printf '%s' "${1:-}" | tr '\n\r\t' '   '
}

gate_store() {
  local status="$1" reason="${2:-}" fix="${3:-}" tmp
  [ -n "${POLYORCH_GATE_RESULT:-}" ] || return 0
  tmp="${POLYORCH_GATE_RESULT}.tmp.$$"
  {
    printf 'status=%s\n' "$status"
    if [ -n "$reason" ]; then
      printf 'reason=%s\n' "$(gate_clean "$reason")"
    fi
    if [ -n "$fix" ]; then
      printf 'fix=%s\n' "$(gate_clean "$fix")"
    fi
  } > "$tmp"
  mv -f "$tmp" "$POLYORCH_GATE_RESULT"
}

gate_finish() {
  local status="$1" reason="${2:-}" fix="${3:-}"
  case "$status" in
    ok|skip|fail) ;;
    *) reason="invalid status '${status}'"; status=fail ;;
  esac
  if [ "$status" = "skip" ]; then
    if [ -z "$reason" ]; then
      reason="skip without reason"; status=fail
    elif [ -z "$fix" ]; then
      reason="skip without fix command"; status=fail
    fi
  fi
  if [ "$status" = "fail" ] && [ -z "$reason" ]; then
    reason="fail without reason"
  fi
  GATE_RESULT_DONE=1
  gate_store "$status" "$reason" "$fix"
  case "$status" in
    ok)   printf 'ok %s%s\n' "$GATE_LEG" "${reason:+: $reason}"; exit 0 ;;
    skip) printf 'skip %s: %s (fix: %s)\n' "$GATE_LEG" "$reason" "$fix"; exit 0 ;;
    fail) printf 'FAIL %s: %s\n' "$GATE_LEG" "$reason"; exit 1 ;;
  esac
}

gate_ok()   { gate_finish ok   "${1:-}" ""; }
gate_skip() { gate_finish skip "${1:-}" "${2:-}"; }
gate_fail() { gate_finish fail "${1:-}" ""; }

# Parent-side validation of one result file.  Fail closed on missing, malformed,
# duplicate-key, unknown-status, or skip-without-reason/fix results.
gate_validate_result() {
  local file="$1" line key val n=0
  local -A seen=()
  VG_STATUS=""; VG_REASON=""; VG_FIX=""; VG_ERROR=""
  if [ ! -f "$file" ]; then
    VG_ERROR="missing result file (leg did not report status)"
    return 1
  fi
  while IFS= read -r line || [ -n "$line" ]; do
    n=$((n + 1))
    case "$line" in
      status=*|reason=*|fix=*) ;;
      *) VG_ERROR="malformed result line $n"; return 1 ;;
    esac
    key="${line%%=*}"
    val="${line#*=}"
    if [ -n "${seen[$key]:-}" ]; then
      VG_ERROR="duplicate result key '$key'"
      return 1
    fi
    seen[$key]=1
    case "$key" in
      status) VG_STATUS="$val" ;;
      reason) VG_REASON="$val" ;;
      fix)    VG_FIX="$val" ;;
    esac
  done < "$file"
  if [ "$n" -lt 1 ] || [ "$n" -gt 3 ]; then
    VG_ERROR="malformed result line count ($n)"
    return 1
  fi
  case "${VG_STATUS:-}" in
    ok|skip|fail) ;;
    *) VG_ERROR="invalid or missing status '${VG_STATUS:-}'"; return 1 ;;
  esac
  if [ "$VG_STATUS" = "skip" ] && { [ -z "$VG_REASON" ] || [ -z "$VG_FIX" ]; }; then
    VG_ERROR="skip requires non-empty reason and fix"
    return 1
  fi
  if [ "$VG_STATUS" = "fail" ] && [ -z "$VG_REASON" ]; then
    VG_ERROR="fail requires non-empty reason"
    return 1
  fi
  return 0
}

# Count passed tests in a redirected cargo test log (0 on none/missing).
gate_test_count() {
  local file="$1"
  [ -f "$file" ] || { printf '0\n'; return 0; }
  awk '/^test result: (ok|FAILED)\. [0-9]+ passed;/ { s += $4 } END { print s + 0 }' "$file"
}

# Non-empty expected test set rule (D235): zero collected tests is a failure.
gate_require_tests() {
  local n
  n="$(gate_test_count "${1:-}")"
  [ "${n:-0}" -gt 0 ]
}
