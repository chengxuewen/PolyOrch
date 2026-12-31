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
  cat > "$tmp/wrapper.sh" <<EOF
#!/usr/bin/env bash
if [ "\$1" = tui ] && { [ "\$2" = -h ] || [ "\$2" = --help ]; }; then
  if [ "\${POLYORCH_STRIP_MARKER:-0}" = "1" ]; then
    "$PWD/polyorch.sh" tui -h | sed 's/Files\/Back/Files toggle/g'
  else
    "$PWD/polyorch.sh" tui -h
  fi
  exit \$?
fi
exec "$PWD/polyorch.sh" "\$@"
EOF
  chmod +x "$tmp/wrapper.sh"
  if ! POLYORCH_ENTRY="$tmp/wrapper.sh" bash "$0" >/dev/null 2>&1; then
    echo "check-entry self-test FAIL: valid wrapper fixture was rejected"
    rm -rf "$tmp"; gate_fail "entry self-test failed"
  fi
  if POLYORCH_ENTRY="$tmp/wrapper.sh" POLYORCH_STRIP_MARKER=1 bash "$0" >/dev/null 2>&1; then
    echo "check-entry self-test FAIL: missing required marker was not caught"
    rm -rf "$tmp"; gate_fail "entry self-test failed"
  fi
  rm -rf "$tmp"
  echo "check-entry self-test ok: valid wrapper green, missing marker red"
  gate_ok "entry self-test"
  exit 0
fi

"$ENTRY" -h >/dev/null 2>&1; chk "-h" 0 $?
"$ENTRY" >/dev/null 2>&1; chk "no-args" 2 $?
"$ENTRY" agents -h >/dev/null 2>&1; chk "agents-help" 0 $?
"$ENTRY" agents status >/dev/null 2>&1; chk "agents-status" 0 $?
"$ENTRY" agents __unknown_agents_sub__ >/dev/null 2>&1; chk "agents-unknown" 2 $?
"$ENTRY" mcp status >/dev/null 2>&1; chk "mcp-status" 0 $?
"$ENTRY" mcp -h >/dev/null 2>&1; chk "mcp-help" 0 $?
"$ENTRY" mcp __unknown_mcp_sub__ >/dev/null 2>&1; chk "mcp-unknown" 2 $?
"$ENTRY" check --list >/dev/null 2>&1; chk "check-list" 0 $?
"$ENTRY" __unknown_command__ >/dev/null 2>&1; chk "unknown-command" 2 $?

tmp="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-entry.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
"$ENTRY" cli -h >/dev/null 2>&1; chk "cli-help" 0 $?
tui_help="$("$ENTRY" tui -h 2>&1)"; chk "tui-help" 0 $?
missing_terms=""
for term in 'full-screen' '--plain' '--no-mouse' '--no-color' 'NO_COLOR' 'Workspace Outline' 'Workspace' 'Files' 'Main' 'Logs' 'Targets (' 'Tasks (' 'Environments (' 'Dependencies (' 'Execution (' 'Needs' 'Used by' 'Action Palette' 'Ctrl-P' 'Ctrl-E' 'Show all' 'pane zoom' 'folds' 'double-click' 'never launches external tools' 'collapsed stubs' 'W/F rail' 'never collapsed' 'scrollbar' 'drag' 'mouse:on' 'mouse:off' 'mouse:unavailable' 'copy-paste' 'clipboard' '--env' 'provider' 'tool hints' 'Notes' 'dry-run' 'frozen' 'protected' 'Actions group' 'Details action bar' 'Logs action bar' 'Clear l' 'default-visible dot directories' 'Files/Back'; do
  if ! printf '%s\n' "$tui_help" | grep -qF -- "$term"; then
    missing_terms="$missing_terms $term"
  fi
done
for bad in 'digit pane' '1/2/3' 'copy/move' 'external editor' '$EDITOR'; do
  if printf '%s\n' "$tui_help" | grep -qF -- "$bad"; then
    missing_terms="$missing_terms forbidden:$bad"
  fi
done
if [ -z "$missing_terms" ]; then
  echo "check-entry: ok tui-help-content"
else
  echo "check-entry: FAIL tui-help-content (missing:$missing_terms)"; rc=1
fi
POLYORCH_BIN="$tmp/missing" "$ENTRY" cli -h >/dev/null 2>&1; chk "cli-help-no-binary" 0 $?
POLYORCH_BIN="$tmp/missing" "$ENTRY" tui --help >/dev/null 2>&1; chk "tui-help-no-binary" 0 $?
args="$tmp/product.args"
fake="$tmp/fake-polyorch"
cat > "$fake" <<FAKE_EOF
#!/usr/bin/env bash
printf '%s\n' "\$PWD" "\$@" > "$args"
exit 0
FAKE_EOF
chmod +x "$fake"
POLYORCH_BIN="$fake" "$ENTRY" cli list --json >/dev/null 2>&1; chk "cli-passthrough" 0 $?
if [ "$(cat "$args")" = "$(pwd -P)
list
--json" ]; then echo "check-entry: ok cli-args"; else echo "check-entry: FAIL cli-args"; rc=1; fi
POLYORCH_BIN="$fake" "$ENTRY" tui --manifest examples/tutorial/polyorch.toml >/dev/null 2>&1; chk "tui-passthrough" 0 $?
if [ "$(cat "$args")" = "$(pwd -P)
tui
--manifest
examples/tutorial/polyorch.toml" ]; then echo "check-entry: ok tui-args"; else echo "check-entry: FAIL tui-args"; rc=1; fi
POLYORCH_BIN="$fake" "$ENTRY" tui examples/tutorial >/dev/null 2>&1; chk "tui-positional-passthrough" 0 $?
if [ "$(cat "$args")" = "$(pwd -P)
tui
$(pwd -P)/examples/tutorial" ]; then echo "check-entry: ok tui-positional-args"; else echo "check-entry: FAIL tui-positional-args"; rc=1; fi
mkdir -p "$tmp/dev"
ENTRY_ABS="$(cd "$(dirname "$ENTRY")" && pwd -P)/$(basename "$ENTRY")"
if (cd "$tmp" && POLYORCH_BIN="$fake" "$ENTRY_ABS" tui --env dev >/dev/null 2>&1); then :; else rc=1; fi
if [ "$(cat "$args")" = "$(pwd -P)
tui
--env
dev" ]; then echo "check-entry: ok tui-env-value-not-rewritten"; else echo "check-entry: FAIL tui-env-value-not-rewritten (got: $(cat "$args" | tr '\n' ' '))"; rc=1; fi
err="$tmp/product.err"
if POLYORCH_BIN="$tmp/missing" "$ENTRY" cli >/dev/null 2>"$err"; then
  echo "check-entry: FAIL missing-binary unexpectedly succeeded"; rc=1
elif grep -q "bootstrap.sh" "$err"; then
  echo "check-entry: ok missing-binary"
else
  echo "check-entry: FAIL missing-binary hint missing"; rc=1
fi

if [ "$rc" -eq 0 ]; then
  gate_ok "entry contract"
else
  gate_fail "entry contract failed"
fi
