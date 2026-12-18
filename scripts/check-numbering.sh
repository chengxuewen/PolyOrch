#!/usr/bin/env bash
# check-numbering.sh -- memory numbering discipline.
# Derives the max D{n}/PIT-{n}/C{n} and asserts no duplicate ids within each file.
set -uo pipefail
# shellcheck source=lib/gate-protocol.sh
source "$(dirname "$0")/lib/gate-protocol.sh"
gate_init
cd "$(dirname "$0")/.." || gate_fail "cannot cd to repo root"

mem=".agents/memorys"
rc=0

check_dups() {
  local file="$1" pattern="$2" label="$3"
  [ -f "$file" ] || return 0
  local dups
  dups="$(grep -oE "$pattern" "$file" | sort | uniq -d)"
  if [ -n "$dups" ]; then
    echo "numbering: FAIL duplicate $label in $file: $dups"
    rc=1
  fi
}

decision_files=("$mem/decisions.md")
for f in "$mem/decisions"/D*-D*.md; do
  [ -f "$f" ] && decision_files+=("$f")
done
for f in "${decision_files[@]}"; do
  # Base D ids must be unique; addendum headings (`## D<n> addendum:`) may repeat the base id.
  dups="$(grep -oE '^## D[0-9]+:' "$f" 2>/dev/null | sort | uniq -d)"
  if [ -n "$dups" ]; then
    echo "numbering: FAIL duplicate D-id in $f: $dups"
    rc=1
  fi
done
check_dups "$mem/pitfalls.md"    '^## PIT-[0-9]+' 'PIT-id'
check_dups "$mem/conventions.md" '^## C[0-9]+' 'C-id'

maxd="$(grep -hoE '^## D[0-9]+' "${decision_files[@]}" 2>/dev/null | grep -oE '[0-9]+' | sort -n | tail -1)"
[ -n "$maxd" ] && echo "numbering: max decision = D$maxd"
if [ "$rc" -eq 0 ]; then
  echo "numbering: PASS"
  gate_ok "memory ids unique"
else
  echo "numbering: FAIL"
  gate_fail "duplicate or invalid memory id"
fi