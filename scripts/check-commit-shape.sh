#!/usr/bin/env bash
# check-commit-shape.sh -- C9 linter for a candidate commit message on stdin.
# Subject: type(scope): imperative, <= 50 advised / 72 hard, no trailing period.
# Body (if longer than one short line): bullets, each line <= 72 chars.
set -uo pipefail

msg="$(cat)"
[ -n "${msg//[[:space:]]/}" ] || { echo "commit-shape: empty message"; exit 1; }

subject="$(printf '%s\n' "$msg" | head -1)"
rc=0

# merge/rebase plumbing is exempt
case "$subject" in
  Merge\ *|fixup!*|squash!*) echo "commit-shape: plumbing subject exempt"; exit 0 ;;
esac

if ! printf '%s' "$subject" | grep -qE '^(feat|fix|refactor|docs|test|chore|perf|ci)(\([a-z0-9_/-]+\))?: [a-z]'; then
  echo "commit-shape: FAIL subject must be 'type(scope): imperative lowercase'"; rc=1
fi
if [ "${#subject}" -gt 72 ]; then
  echo "commit-shape: FAIL subject > 72 chars (${#subject})"; rc=1
fi
case "$subject" in *.) echo "commit-shape: FAIL subject ends with a period"; rc=1 ;; esac

# body: skip the blank line after subject; every non-empty line must be a bullet or 2-space continuation
body="$(printf '%s\n' "$msg" | tail -n +2)"
if [ -n "${body//[[:space:]]/}" ]; then
  while IFS= read -r line; do
    [ -z "$line" ] && continue
    case "$line" in
      "- "*|"* "*|"  "*|"Signed-off-by: "*) : ;;
      *) echo "commit-shape: FAIL body line not a bullet/continuation: $line"; rc=1 ;;
    esac
    if [ "${#line}" -gt 72 ]; then
      echo "commit-shape: FAIL body line > 72 chars: $line"; rc=1
    fi
  done <<EOF
$body
EOF
fi

[ "$rc" -eq 0 ] && echo "commit-shape: PASS"
exit "$rc"