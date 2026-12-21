#!/usr/bin/env bash
# check-entry.sh -- governance front-door contract (polyorch.sh).
set -uo pipefail
source "$(dirname "$0")/lib/gate-protocol.sh"
gate_init
cd "$(dirname "$0")/.." || gate_fail "cannot cd to repo root"
ENTRY="${POLYORCH_ENTRY:-./polyorch.sh}"
rc=0

chk() {
  if [ "$2" = "$3" ]; then echo "check-entry: ok $1 (=$3)"; else echo "check-entry: FAIL $1 expected=$2 actual=$3"; rc=1; fi
}

if [ "${1:-}" = "--self-test" ]; then
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-entry-selftest.XXXXXX")"
  printf '#!/usr/bin/env bash\nexit 0\n' > "$tmp/polyorch.sh"
  chmod +x "$tmp/polyorch.sh"
  if POLYORCH_ENTRY="$tmp/polyorch.sh" bash "$0" >/dev/null 2>&1; then
    echo "check-entry self-test FAIL: broken no-args contract was not caught"
    rm -rf "$tmp"; gate_fail "entry self-test failed"
  fi
  rm -rf "$tmp"
  echo "check-entry self-test ok: planted contract violation red"
  gate_ok "entry self-test"
  exit 0
fi

"$ENTRY" -h >/dev/null 2>&1; chk "-h" 0 $?
"$ENTRY" >/dev/null 2>&1; chk "no-args" 2 $?
"$ENTRY" agents status >/dev/null 2>&1; chk "agents-status" 0 $?
"$ENTRY" mcp status >/dev/null 2>&1; chk "mcp-status" 0 $?
"$ENTRY" check --list >/dev/null 2>&1; chk "check-list" 0 $?
"$ENTRY" __unknown_command__ >/dev/null 2>&1; chk "unknown-command" 2 $?

if [ "$rc" -eq 0 ]; then
  gate_ok "entry contract"
else
  gate_fail "entry contract failed"
fi
