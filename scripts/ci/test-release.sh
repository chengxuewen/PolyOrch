#!/usr/bin/env bash
# test-release.sh -- release archive / version consistency / clean-tag negative proofs (T1B-1).
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
T="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-release-test.XXXXXX")"
trap 'rm -rf "$T"' EXIT
fail() { echo "test-release FAIL: $*" >&2; exit 1; }
BIN="${POLYORCH_RELEASE_TEST_BINARY:-$ROOT/target/debug/polyorch}"
if [ ! -x "$BIN" ]; then
  ( cd "$ROOT" && cargo build --locked --bin polyorch ) || fail "cannot build test binary"
fi
REPO="$T/repo"
mkdir -p "$REPO/docs/governance"
cp "$ROOT/Cargo.toml" "$ROOT/LICENSE" "$ROOT/LICENSE-MIT" "$ROOT/LICENSE-APACHE" "$ROOT/THIRD_PARTY_NOTICES" "$ROOT/.polyorch-version" "$REPO/"
cp "$ROOT/docs/governance/dependency-license-manifest.json" "$REPO/docs/governance/"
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
bash "$ROOT/scripts/release/build-release.sh" --repo "$REPO" --out-dir "$OUT" --binary "$BIN" --pixi "$FAKE_PIXI" >"$T/build.log" 2>&1 || fail "build-release failed: $(tail -5 "$T/build.log")"
ARCHIVE="$OUT/polyorch-v0.1.0-x86_64-unknown-linux-gnu.tar.gz"
[ -f "$ARCHIVE" ] || fail "archive missing"
[ -f "$ARCHIVE.sha256" ] || fail "checksum file missing"
grep -q "integrity only" "$T/build.log" || fail "integrity-only wording missing"
python3 "$ROOT/scripts/ci/check-release-metadata.py" --repo "$REPO" --archive "$ARCHIVE" --sha256 "$ARCHIVE.sha256" >/dev/null || fail "archive validation failed"
tar -tzf "$ARCHIVE" > "$T/archive-list.txt"
for member in ./polyorch ./pixi ./release-metadata.json ./docs/governance/dependency-license-manifest.json ./THIRD_PARTY_NOTICES ./LICENSE-APACHE ./LICENSE-MIT ./.polyorch-version; do
  grep -qxF "$member" "$T/archive-list.txt" || fail "archive missing $member"
done

# Tampered archive rejected by checksum check.
cp "$ARCHIVE" "$T/tampered.tar.gz"
printf 'x' >> "$T/tampered.tar.gz"
if python3 "$ROOT/scripts/ci/check-release-metadata.py" --repo "$REPO" --archive "$T/tampered.tar.gz" --sha256 "$ARCHIVE.sha256" >/dev/null 2>&1; then
  fail "tampered archive accepted"
fi

# Wrong --pixi executable version is rejected before staging.
WRONG_PIXI="$T/wrong-pixi"
printf '#!/bin/sh\necho "pixi 0.0.0"\n' > "$WRONG_PIXI"
chmod 755 "$WRONG_PIXI"
if bash "$ROOT/scripts/release/build-release.sh" --repo "$REPO" --out-dir "$T/out-wrongpixi" --binary "$BIN" --pixi "$WRONG_PIXI" >"$T/wrong-pixi.log" 2>&1; then
  fail "wrong pixi version accepted"
fi
grep -q "pixi binary version mismatch" "$T/wrong-pixi.log" || fail "wrong pixi rejection missing reason"

# Default download path verifies the pinned checksum before staging.
FAKE_CURL_DIR="$T/fake-curl"
mkdir -p "$FAKE_CURL_DIR"
cat > "$FAKE_CURL_DIR/curl" <<'SH'
#!/bin/sh
out=""
while [ $# -gt 0 ]; do
  if [ "$1" = "-o" ]; then out="$2"; shift 2; else shift; fi
done
[ -n "$out" ] || exit 1
printf 'not-the-pinned-pixi' > "$out"
SH
chmod 755 "$FAKE_CURL_DIR/curl"
if PATH="$FAKE_CURL_DIR:$PATH" bash "$ROOT/scripts/release/build-release.sh" --repo "$REPO" --out-dir "$T/out-download" --binary "$BIN" >"$T/download.log" 2>&1; then
  fail "unverified pixi download accepted"
fi
grep -q "pixi checksum mismatch" "$T/download.log" || fail "download checksum rejection missing reason"

# Untracked file blocks release guard.
printf 'dirty\n' > "$REPO/untracked.txt"
if bash "$ROOT/scripts/release/build-release.sh" --repo "$REPO" --out-dir "$T/out-dirty" --binary "$BIN" >/dev/null 2>&1; then
  fail "dirty worktree accepted"
fi
rm "$REPO/untracked.txt"

# Missing/mismatched tag blocks release.
git -C "$REPO" tag -d v0.1.0 >/dev/null
if bash "$ROOT/scripts/release/build-release.sh" --repo "$REPO" --out-dir "$T/out-untagged" --binary "$BIN" >/dev/null 2>&1; then
  fail "untagged HEAD accepted"
fi
git -C "$REPO" tag v0.1.0
git -C "$REPO" tag -d v0.1.0 >/dev/null
git -C "$REPO" tag v0.2.0
if bash "$ROOT/scripts/release/build-release.sh" --repo "$REPO" --out-dir "$T/out-wrongtag" --binary "$BIN" >/dev/null 2>&1; then
  fail "wrong tag accepted"
fi
git -C "$REPO" tag -d v0.2.0 >/dev/null
git -C "$REPO" tag v0.1.0

# Dev override env/file blocks release before tagging/clean checks.
if POLYORCH_DEV_SOURCE=/tmp/dev-bin bash "$ROOT/scripts/release/build-release.sh" --repo "$REPO" --out-dir "$T/out-env" --binary "$BIN" >/dev/null 2>&1; then
  fail "POLYORCH_DEV_SOURCE accepted"
fi
printf 'source = "/tmp/dev-bin"\n' > "$REPO/.polyorch.local.toml"
if bash "$ROOT/scripts/release/build-release.sh" --repo "$REPO" --out-dir "$T/out-local" --binary "$BIN" >/dev/null 2>&1; then
  fail ".polyorch.local.toml dev override accepted"
fi
rm -f "$REPO/.polyorch.local.toml"

# Dirty submodule blocks release.
SUBSRC="$T/subsrc"
mkdir -p "$SUBSRC"
printf 'sub\n' > "$SUBSRC/file.txt"
git -C "$SUBSRC" init -q
git -C "$SUBSRC" config user.email t@example.invalid
git -C "$SUBSRC" config user.name t
git -C "$SUBSRC" add .
git -C "$SUBSRC" commit -q -m "sub base"
git -C "$REPO" -c protocol.file.allow=always submodule add -q "$SUBSRC" sub >/dev/null 2>&1 || fail "cannot create test submodule"
git -C "$REPO" add .gitmodules sub
git -C "$REPO" commit -q -m "add submodule"
git -C "$REPO" tag -f v0.1.0 >/dev/null
printf 'dirty\n' > "$REPO/sub/dirty.txt"
if bash "$ROOT/scripts/release/build-release.sh" --repo "$REPO" --out-dir "$T/out-sub" --binary "$BIN" >/dev/null 2>&1; then
  fail "dirty submodule accepted"
fi
rm -f "$REPO/sub/dirty.txt"

# Cargo/.polyorch-version mismatch blocks release.
printf '0.2.0\n' > "$REPO/.polyorch-version"
if python3 "$ROOT/scripts/ci/check-release-metadata.py" --repo "$REPO" >/dev/null 2>&1; then
  fail "version mismatch accepted"
fi
printf '0.1.0\n' > "$REPO/.polyorch-version"

# Malicious archive rejected.
python3 - "$BIN" "$T/mal.tar.gz" <<'PY'
import io, pathlib, sys, tarfile
data = pathlib.Path(sys.argv[1]).read_bytes()
with tarfile.open(sys.argv[2], "w:gz") as tf:
    info = tarfile.TarInfo("polyorch"); info.size = len(data); info.mode = 0o755
    tf.addfile(info, io.BytesIO(data))
    link = tarfile.TarInfo("evil"); link.type = tarfile.SYMTYPE; link.linkname = "polyorch"
    tf.addfile(link)
PY
if python3 "$ROOT/scripts/ci/check-release-metadata.py" --repo "$REPO" --archive "$T/mal.tar.gz" >/dev/null 2>&1; then
  fail "malicious archive accepted"
fi

echo "test-release: PASS (archive/checksum/clean-tag/version/malicious proofs)"
