#!/usr/bin/env bash
# check-entry.sh -- the entry front door contract (polyorch.sh).
# Verifies the exit-code + toolchain-mode contract so it cannot silently drift:
#   -h                                 -> 0
#   no args                            -> 2
#   version                            -> 0, semver from CMakeLists.txt
#   static agents/mcp/check            -> 0 (no pixi required)
#   POLYORCH_TOOLCHAIN=native <bad>    -> 127 (bad command on system PATH)
#   POLYORCH_TOOLCHAIN=native true     -> 0, forwarded directly
#   POLYORCH_TOOLCHAIN=bogus           -> 2
#   POLYORCH_TOOLCHAIN=pixi (no pixi)  -> 127
set -uo pipefail
# shellcheck source=lib/gate-protocol.sh
source "$(dirname "$0")/lib/gate-protocol.sh"
gate_init
cd "$(dirname "$0")/.." || gate_fail "cannot cd to repo root"
rc=0

chk() {  # chk <label> <expected> <actual>
  if [ "$2" = "$3" ]; then echo "check-entry: ok $1 (=$3)"; else echo "check-entry: FAIL $1 expected=$2 actual=$3"; rc=1; fi
}

./polyorch.sh -h >/dev/null 2>&1; chk "-h" 0 $?
./polyorch.sh  >/dev/null 2>&1; chk "no-args" 2 $?
./polyorch.sh version >/dev/null 2>&1; chk "version" 0 $?
v="$(./polyorch.sh version 2>/dev/null)"
if printf '%s\n' "$v" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+'; then
  echo "check-entry: ok version-format ($v)"
else
  echo "check-entry: FAIL version-format expected semver got '$v'"; rc=1
fi
./polyorch.sh agents status >/dev/null 2>&1; chk "agents-status" 0 $?
./polyorch.sh mcp status >/dev/null 2>&1; chk "mcp-status" 0 $?
./polyorch.sh check --list >/dev/null 2>&1; chk "check-list" 0 $?

# bad-mode guard is toolchain-independent
POLYORCH_TOOLCHAIN=bogus ./polyorch.sh true >/dev/null 2>&1; chk "bad-mode" 2 $?

# forced native runs the argv directly: an absent command is a shell 127
POLYORCH_TOOLCHAIN=native ./polyorch.sh __polyorch_no_such_cmd__ >/dev/null 2>&1; chk "native-forward-127" 127 $?
POLYORCH_TOOLCHAIN=native ./polyorch.sh true >/dev/null 2>&1; chk "native-forward-ok" 0 $?

# forced pixi without pixi must refuse (127), not silently fall back.
# Run with a stripped PATH/HOME so the check executes even when pixi is installed.
presence_tmp="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-entry.XXXXXX")"
ln -s "$(command -v dirname)" "$presence_tmp/dirname"
env PATH="$presence_tmp" HOME="$presence_tmp/nohome" POLYORCH_TOOLCHAIN=pixi \
  "${BASH:-bash}" ./polyorch.sh true >/dev/null 2>&1
chk "pixi-required-127" 127 $?
rm -rf "$presence_tmp"

if [ "$rc" -eq 0 ]; then
  gate_ok "entry contract"
else
  gate_fail "entry contract failed"
fi
