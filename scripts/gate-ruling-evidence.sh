#!/usr/bin/env bash
# gate-ruling-evidence.sh -- a claim in the ledger names its evidence (C0 evidence discipline).
#
# In every entry of .agents/memorys/decisions.md and its verbatim chunks under
# .agents/memorys/decisions/ numbered APPLIES_FROM or later, a sentence that says
# something is covered, tested or proven names the test or the command that does it.
#
# Self-test first: plant an unnamed coverage claim (red), then a named one (green).
set -uo pipefail
# shellcheck source=lib/gate-protocol.sh
source "$(dirname "$0")/lib/gate-protocol.sh"
gate_init
cd "$(dirname "$0")/.." || gate_fail "cannot cd to repo root"

LEDGER=".agents/memorys/decisions.md"
APPLIES_FROM=52
CLAIM='covered by|stays covered|remains covered|is tested|are tested|tested by|verified by|proven by|is checked by|are checked by'
NAMED='`[^`]+`|bash tests/|cmake -P|scripts/'

scan() {
  awk -v from="$2" -v claim="$CLAIM" -v named="$NAMED" '
    /^## D[0-9]+:/ {
      n = $2; sub(/^D/, "", n); sub(/:$/, "", n)
      on = (n + 0 >= from + 0)
      next
    }
    on { text = text " " $0 }
    END {
      count = split(text, s, /[.!?] /)
      for (i = 1; i <= count; i++) {
        if (s[i] ~ claim && s[i] !~ named) print s[i]
      }
    }' "$1"
}

self_test() {
  local tmp bad good
  tmp="$(mktemp)"
  trap 'rm -f "${tmp:-}"' EXIT

  printf '## D%s: self-test\nThe behavior stays covered by the tests that supply time.\n' \
    "$APPLIES_FROM" > "$tmp"
  bad="$(scan "$tmp" "$APPLIES_FROM")"
  if [ -z "$bad" ]; then
    echo "gate-ruling-evidence self-test FAILED: unnamed coverage claim was not caught"
    return 1
  fi

  printf '## D%s: self-test\nThe behavior is covered by `bash tests/run.sh`.\n' \
    "$APPLIES_FROM" > "$tmp"
  good="$(scan "$tmp" "$APPLIES_FROM")"
  if [ -n "$good" ]; then
    echo "gate-ruling-evidence self-test FAILED: named claim was flagged: $good"
    return 1
  fi
  echo "ok   ruling-evidence self-test: unnamed red, named green"
}

if [ ! -f "$LEDGER" ]; then
  echo "ruling-evidence: required ledger missing at $LEDGER"
  gate_fail "required ledger missing at $LEDGER"
fi

self_test || gate_fail "self-test failed"

out=""
for f in "$LEDGER" "$(dirname "$LEDGER")"/decisions/D*-D*.md; do
  [ -f "$f" ] || continue
  part="$(scan "$f" "$APPLIES_FROM")"
  if [ -n "$part" ]; then
    out="${out}${part}"$'\n'
  fi
done
if [ -n "$out" ]; then
  echo "FAIL ruling-evidence: a claim names no test or command (name it, or call it an assumption):"
  printf '%s\n' "$out" | head -5
  gate_fail "an evidence claim names no test or command"
fi
echo "ok   ruling-evidence: every coverage claim from D${APPLIES_FROM} on names its test"
gate_ok "every coverage claim from D${APPLIES_FROM} on names its test"
