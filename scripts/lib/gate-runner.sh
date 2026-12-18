#!/usr/bin/env bash
# gate-runner.sh -- parent-side tri-state accounting for scripts/check.sh (D235).
# Sourced by check.sh and scripts/gate-selftest.sh; never a second gate definition.
#
# Contract:
#   - every leg runs in a subshell with POLYORCH_GATE_RESULT pointing at a fresh
#     per-leg result file and GATE_LEG naming the leg;
#   - the parent reads ONLY that result file and validates it with
#     gate_validate_result (gate-protocol.sh); child stdout is sanitized and can
#     never forge another leg's status;
#   - missing/malformed results, exit-code mismatches, and unknown legs are fail;
#   - a skip is allowed only for a named optional environment precondition; in
#     strict mode a skip on a required leg is converted into fail;
#   - a zero-test leg is fail (legs call gate_require_tests).

GR_STRICT=0
GR_OK=0
GR_SKIP=0
GR_OPT_SKIP=0
GR_FAIL=0
GR_SKIP_LIST=()
GR_FAIL_LIST=()
GR_RESULTS_FILE=""
GR_WORKDIR=""
GR_REPORT_DIR=""

gate_runner_init() {
  GR_STRICT="${1:-0}"
  GR_RESULTS_FILE="${2:-}"
  GR_WORKDIR="${3:-}"
  GR_REPORT_DIR="${4:-}"
  GR_OK=0
  GR_SKIP=0
  GR_OPT_SKIP=0
  GR_FAIL=0
  GR_SKIP_LIST=()
  GR_FAIL_LIST=()
  if [ -n "$GR_RESULTS_FILE" ]; then
    : > "$GR_RESULTS_FILE"
  fi
}

# gate_runner_run_leg <leg> <required|optional> <optional-metadata> <func>
# Returns 0 when the leg is accounted as ok or an allowed skip (optional, or
# non-strict required skip); returns 1 on fail (including strict required skip).
gate_runner_run_leg() {
  local leg="$1" req="$2" meta="${3:-}" func="$4"
  local result log rc status reason fix line
  result="$GR_WORKDIR/$leg.result"
  log="$GR_WORKDIR/$leg.log"
  rm -f "$result"
  (
    export POLYORCH_GATE_RESULT="$result"
    export GATE_LEG="$leg"
    export POLYORCH_GATE_STRICT="$GR_STRICT"
    "$func"
  ) >"$log" 2>&1
  rc=$?

  status=""; reason=""; fix=""
  if gate_validate_result "$result"; then
    status="$VG_STATUS"
    reason="$VG_REASON"
    fix="$VG_FIX"
    if [ "$status" = "fail" ] && [ "$rc" -eq 0 ]; then
      reason="contract violation: status=fail but exit code 0"
      status=fail
    elif [ "$status" != "fail" ] && [ "$rc" -ne 0 ]; then
      reason="contract violation: status=$status but exit code $rc"
      status=fail
    fi
  else
    status=fail
    reason="contract violation: $VG_ERROR (exit $rc)"
  fi

  if [ "$status" = "skip" ] && [ "$req" = "required" ] && [ "$GR_STRICT" = "1" ]; then
    status=fail
    reason="required leg skipped in strict mode: $reason"
  fi

  case "$status" in
    fail)
      GR_FAIL=$((GR_FAIL + 1))
      GR_FAIL_LIST+=("$leg: $reason")
      ;;
    skip)
      if [ "$req" = "optional" ]; then
        GR_OPT_SKIP=$((GR_OPT_SKIP + 1))
      else
        GR_SKIP=$((GR_SKIP + 1))
      fi
      GR_SKIP_LIST+=("$leg [$req]: $reason${fix:+ (fix: $fix)}${meta:+ [$meta]}")
      ;;
    ok)
      GR_OK=$((GR_OK + 1))
      ;;
  esac

  if [ "$status" != "ok" ] || [ "${GR_VERBOSE:-0}" = "1" ]; then
    while IFS= read -r line || [ -n "$line" ]; do
      printf '  | %s\n' "$line"
    done < "$log"
  fi
  case "$status" in
    ok)   printf '[ok] %s\n' "$leg" ;;
    skip) printf '[skip] %s (%s): %s\n' "$leg" "$req" "$reason" ;;
    fail) printf '[FAIL] %s: %s\n' "$leg" "$reason" ;;
  esac

  if [ -n "$GR_RESULTS_FILE" ]; then
    printf '%s\t%s\t%s\t%s\n' "$leg" "$status" "$req" \
      "$(printf '%s' "$reason" | tr '\t\n\r' '   ')" >> "$GR_RESULTS_FILE"
  fi
  if [ -n "$GR_REPORT_DIR" ]; then
    mkdir -p "$GR_REPORT_DIR" 2>/dev/null || true
    cp -f "$log" "$GR_REPORT_DIR/$leg.log" 2>/dev/null || true
  fi
  [ "$status" != "fail" ]
}

# Prints the deterministic summary and reports whether the run is green.
# Local mode: green when fail=0 (skips stay visible and counted, never ok).
# Strict mode: green only when fail=0 and zero required-leg skips; whitelisted
# optional skips stay recorded in the summary/artifact.
gate_runner_summary() {
  local label="local" s
  [ "$GR_STRICT" = "1" ] && label="strict"
  printf '%s\n' "----"
  printf 'check.sh: mode=%s ok=%d skip=%d optional_skip=%d fail=%d\n' \
    "$label" "$GR_OK" "$GR_SKIP" "$GR_OPT_SKIP" "$GR_FAIL"
  if [ "${#GR_SKIP_LIST[@]}" -gt 0 ]; then
    printf 'skip list:\n'
    for s in "${GR_SKIP_LIST[@]}"; do
      printf '  %s\n' "$s"
    done
  fi
  if [ "$GR_FAIL" -ne 0 ]; then
    return 1
  fi
  if [ "$GR_STRICT" = "1" ] && [ "$GR_SKIP" -ne 0 ]; then
    return 1
  fi
  return 0
}
