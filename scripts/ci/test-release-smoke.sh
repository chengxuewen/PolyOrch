#!/usr/bin/env bash
# test-release-smoke.sh -- minimal + old-glibc smoke legs against a locally built release archive.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
T="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-release-smoke-test.XXXXXX")"
trap 'rm -rf "$T"' EXIT
BIN="${POLYORCH_RELEASE_TEST_BINARY:-$ROOT/target/release/polyorch}"
if [ ! -x "$BIN" ]; then
  ( cd "$ROOT" && cargo build --release --locked --bin polyorch ) || { echo "test-release-smoke: cannot build release binary" >&2; exit 1; }
fi
REPO="$T/repo"
mkdir -p "$REPO/docs/governance"
cp "$ROOT/Cargo.toml" "$ROOT/LICENSE" "$ROOT/LICENSE-MIT" "$ROOT/LICENSE-APACHE" "$ROOT/THIRD_PARTY_NOTICES" "$ROOT/.polyorch-version" "$REPO/"
cp "$ROOT/docs/governance/dependency-license-manifest.json" "$ROOT/docs/governance/release-compatibility-baseline.json" "$REPO/docs/governance/"
printf 'README\n' > "$REPO/README.md"
git -C "$REPO" init -q
git -C "$REPO" config user.email t@example.invalid
git -C "$REPO" config user.name t
git -C "$REPO" add .
git -C "$REPO" commit -q -m "release fixture"
git -C "$REPO" tag v0.1.0
OUT="$T/out"
bash "$ROOT/scripts/release/build-release.sh" --repo "$REPO" --out-dir "$OUT" --binary "$BIN" >/dev/null || { echo "test-release-smoke: archive build failed" >&2; exit 1; }
ARCHIVE="$OUT/polyorch-v0.1.0-x86_64-unknown-linux-gnu.tar.gz"
bash "$ROOT/scripts/ci/old-glibc-smoke.sh" --archive "$ARCHIVE" || exit 1
bash "$ROOT/scripts/ci/release-smoke.sh" --archive "$ARCHIVE" || exit 1
echo "test-release-smoke: PASS"
