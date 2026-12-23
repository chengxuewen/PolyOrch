#!/usr/bin/env bash
# test-release-smoke.sh -- minimal + old-glibc smoke legs against a locally built release archive.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
T="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-release-smoke-test.XXXXXX")"
trap 'rm -rf "$T"' EXIT
BIN="${POLYORCH_RELEASE_TEST_BINARY:-$ROOT/target/release/polyorch}"
if [ -z "${POLYORCH_RELEASE_TEST_BINARY:-}" ]; then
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
FAKE_PIXI="$T/fake-pixi"
printf '#!/bin/sh\necho "pixi 0.87.0"\n' > "$FAKE_PIXI"
chmod 755 "$FAKE_PIXI"
OUT="$T/out"
bash "$ROOT/scripts/release/build-release.sh" --repo "$REPO" --out-dir "$OUT" --binary "$BIN" --pixi "$FAKE_PIXI" >/dev/null || { echo "test-release-smoke: archive build failed" >&2; exit 1; }
ARCHIVE="$OUT/polyorch-v0.1.0-x86_64-unknown-linux-gnu.tar.gz"
bash "$ROOT/scripts/ci/old-glibc-smoke.sh" --archive "$ARCHIVE" || exit 1
bash "$ROOT/scripts/ci/release-smoke.sh" --archive "$ARCHIVE" || exit 1
# Validation must happen before extraction/network: a tampered archive fails closed.
mkdir -p "$T/bad"
cp "$ARCHIVE" "$T/bad/bad.tar.gz"
cp "$ARCHIVE.sha256" "$T/bad/bad.tar.gz.sha256"
printf 'x' >> "$T/bad/bad.tar.gz"
if bash "$ROOT/scripts/ci/release-smoke.sh" --archive "$T/bad/bad.tar.gz" >/dev/null 2>&1; then
  echo "test-release-smoke: tampered archive accepted" >&2; exit 1
fi
if bash "$ROOT/scripts/ci/old-glibc-smoke.sh" --archive "$T/bad/bad.tar.gz" >/dev/null 2>&1; then
  echo "test-release-smoke: tampered archive accepted by old-glibc smoke" >&2; exit 1
fi
echo "test-release-smoke: PASS"
