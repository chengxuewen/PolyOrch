#!/usr/bin/env bash
# install-hooks.sh -- copy the project hooks into .git/hooks (never use hooksPath).
set -euo pipefail
cd "$(dirname "$0")/.." || exit 2
hooks_dir="$(git rev-parse --git-path hooks)"
mkdir -p "$hooks_dir"
cp scripts/hooks/pre-commit "$hooks_dir/pre-commit"
cp scripts/hooks/commit-msg "$hooks_dir/commit-msg"
chmod +x "$hooks_dir/pre-commit" "$hooks_dir/commit-msg"
echo "installed hooks -> $hooks_dir"