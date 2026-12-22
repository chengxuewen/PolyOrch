#!/usr/bin/env bash
# build-release.sh -- build the Linux x64 release archive from a clean tagged commit (T1B-1).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
REPO="$ROOT"
OUT_DIR=""
BINARY=""
TARGET="x86_64-unknown-linux-gnu"
COMPAT=""
usage() {
  echo "usage: build-release.sh [--repo DIR] [--out-dir DIR] [--binary PATH] [--target TARGET] [--compat-baseline FILE]"
}
while [ "$#" -gt 0 ]; do
  case "$1" in
    --repo) REPO="$2"; shift 2 ;;
    --out-dir) OUT_DIR="$2"; shift 2 ;;
    --binary) BINARY="$2"; shift 2 ;;
    --target) TARGET="$2"; shift 2 ;;
    --compat-baseline) COMPAT="$2"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "build-release: unknown argument $1" >&2; usage >&2; exit 2 ;;
  esac
done
[ -n "$OUT_DIR" ] || { echo "build-release: --out-dir is required" >&2; exit 2; }
VERSION="$(tr -d '\n' < "$REPO/.polyorch-version")"
python3 "$ROOT/scripts/ci/check-release-metadata.py" --repo "$REPO" --version "$VERSION" --require-clean --require-tag
if [ -z "$BINARY" ]; then
  ( cd "$REPO" && cargo build --release --locked --bin polyorch )
  BINARY="$REPO/target/release/polyorch"
fi
[ -x "$BINARY" ] || { echo "build-release: binary is missing or not executable: $BINARY" >&2; exit 1; }
if [ -z "$COMPAT" ] && [ -f "$REPO/docs/governance/release-compatibility-baseline.json" ]; then
  COMPAT="$REPO/docs/governance/release-compatibility-baseline.json"
fi
STAGE="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-release-stage.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
chmod 700 "$STAGE"
mkdir -p "$STAGE/docs/governance"
cp "$BINARY" "$STAGE/polyorch"
chmod 755 "$STAGE/polyorch"
for f in LICENSE LICENSE-MIT LICENSE-APACHE THIRD_PARTY_NOTICES .polyorch-version; do
  [ -f "$REPO/$f" ] || { echo "build-release: source file missing: $f" >&2; exit 1; }
  cp "$REPO/$f" "$STAGE/$f"
done
[ -f "$REPO/docs/governance/dependency-license-manifest.json" ] || { echo "build-release: dependency license manifest missing" >&2; exit 1; }
cp "$REPO/docs/governance/dependency-license-manifest.json" "$STAGE/docs/governance/dependency-license-manifest.json"
ARCHIVE_NAME="polyorch-v${VERSION}-${TARGET}.tar.gz"
BUILD_IMAGE="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["build_image"]["ref"])' "$ROOT/scripts/ci/pins.json")"
if [ -n "$COMPAT" ] && [ -f "$COMPAT" ]; then
  cp "$COMPAT" "$STAGE/release-compatibility-baseline.json"
  COMPAT_JSON="$(cat "$COMPAT")"
else
  COMPAT_JSON="null"
fi
python3 - "$STAGE/release-metadata.json" "$VERSION" "$TARGET" "$ARCHIVE_NAME" "$BUILD_IMAGE" "$COMPAT_JSON" <<'PY'
import json, sys
path, version, target, archive, image, compat = sys.argv[1:]
metadata = {
    "schemaVersion": 1,
    "version": version,
    "target": target,
    "archive": archive,
    "checksum": {"algorithm": "sha256", "file": archive + ".sha256", "meaning": "download integrity only; not publisher authentication"},
    "buildImage": image,
    "compatibilityBaseline": json.loads(compat),
}
open(path, "w", encoding="utf-8").write(json.dumps(metadata, indent=2) + "\n")
PY
mkdir -p "$OUT_DIR"
ARCHIVE="$OUT_DIR/$ARCHIVE_NAME"
( cd "$STAGE" && tar --sort=name --mtime='UTC 1970-01-01' --owner=0 --group=0 --numeric-owner -cf - . | gzip -n -9 > "$ARCHIVE" )
HASH="$(sha256sum "$ARCHIVE" | awk '{print $1}')"
printf '%s  %s\n' "$HASH" "$ARCHIVE_NAME" > "$ARCHIVE.sha256"
python3 "$ROOT/scripts/ci/check-release-metadata.py" --repo "$REPO" --version "$VERSION" \
  --archive "$ARCHIVE" --sha256 "$ARCHIVE.sha256"
echo "release archive: $ARCHIVE"
echo "checksum: $ARCHIVE.sha256 (SHA-256 integrity only, not publisher authentication)"
