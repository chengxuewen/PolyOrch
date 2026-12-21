#!/usr/bin/env bash
# run-lane.sh -- single local/CI entrypoint for the new-line lanes.
# usage: run-lane.sh <fast|msrv|integration|security|system|perf>
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
cd "$ROOT" || exit 2
if [ -d "$HOME/.cargo/bin" ]; then PATH="$HOME/.cargo/bin:$PATH"; fi
export PATH
LANES_DIR="${POLYORCH_CI_LANES_DIR:-$ROOT/scripts/ci/lanes}"

usage() { echo "usage: run-lane.sh <fast|msrv|integration|security|system|perf>"; }

if [ "${1:-}" = "--self-test" ]; then
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-lane-selftest.XXXXXX")"
  : > "$tmp/empty.manifest"
  printf '# only comment\n\n' > "$tmp/blank.manifest"
  printf 'true\n' > "$tmp/fast.manifest"
  printf 'false\n' > "$tmp/perf.manifest"
  for bad in empty blank; do
    if POLYORCH_CI_LANES_DIR="$tmp" bash "$0" "$bad" >/dev/null 2>&1; then
      echo "run-lane self-test FAIL: $bad manifest was accepted"
      rm -rf "$tmp"; exit 1
    fi
  done
  if POLYORCH_CI_LANES_DIR="$tmp" bash "$0" msrv >/dev/null 2>&1; then
    echo "run-lane self-test FAIL: missing manifest was accepted"
    rm -rf "$tmp"; exit 1
  fi
  if ! POLYORCH_CI_LANES_DIR="$tmp" bash "$0" fast >/dev/null 2>&1; then
    echo "run-lane self-test FAIL: valid manifest failed"
    rm -rf "$tmp"; exit 1
  fi
  if POLYORCH_CI_LANES_DIR="$tmp" bash "$0" perf >/dev/null 2>&1; then
    echo "run-lane self-test FAIL: failing command did not propagate non-zero"
    rm -rf "$tmp"; exit 1
  fi
  rm -rf "$tmp"
  echo "run-lane self-test ok: empty/blank/missing/failing red, valid green"
  exit 0
fi

lane="${1:-}"
case "$lane" in fast|msrv|integration|security|system|perf) ;; *) usage >&2; exit 2 ;; esac
manifest="$LANES_DIR/$lane.manifest"
if [ ! -f "$manifest" ]; then
  echo "run-lane: missing manifest for lane '$lane': $manifest" >&2
  exit 1
fi
mapfile -t cmds < <(sed -e 's/^[[:space:]]*#.*$//' -e 's/[[:space:]]*$//' "$manifest" | sed '/^[[:space:]]*$/d')
if [ "${#cmds[@]}" -eq 0 ]; then
  echo "run-lane: lane '$lane' has an empty expected-suite manifest (fails closed)" >&2
  exit 1
fi
echo "=== lane: $lane (${#cmds[@]} suite(s)) ==="
rc=0
for cmd in "${cmds[@]}"; do
  echo "--- $cmd"
  if ! timeout "${POLYORCH_LANE_TIMEOUT:-900}" bash -c "$cmd"; then
    echo "--- FAIL: $cmd"
    rc=1
  fi
done
if [ "$rc" -eq 0 ]; then echo "=== lane $lane: PASS ==="; else echo "=== lane $lane: FAIL ==="; fi
exit "$rc"
