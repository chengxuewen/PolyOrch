#!/usr/bin/env bash
# old-glibc-smoke.sh -- unconditional pinned-image smoke of the release archive (T1B-1/T1B-2).
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
ARCHIVE=""
usage() { echo "usage: old-glibc-smoke.sh --archive <release.tar.gz>"; }
while [ "$#" -gt 0 ]; do
  case "$1" in
    --archive) ARCHIVE="$2"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "old-glibc-smoke: unknown argument $1" >&2; usage >&2; exit 2 ;;
  esac
done
[ -n "$ARCHIVE" ] && [ -f "$ARCHIVE" ] || { echo "old-glibc-smoke: --archive <file> required" >&2; exit 2; }
for tool in bwrap curl tar python3 readelf; do
  command -v "$tool" >/dev/null 2>&1 || { echo "old-glibc-smoke: $tool required" >&2; exit 1; }
done
# shellcheck disable=SC1091
. "$ROOT/scripts/ci/lib-pinned-rootfs.sh"
T="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-old-glibc.XXXXXX")"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/rootfs" "$T/payload" "$T/workspace"
# Validate archive structure and checksum BEFORE any extraction or network fetch.
[ -f "$ARCHIVE.sha256" ] || { echo "old-glibc-smoke: missing checksum file $ARCHIVE.sha256" >&2; exit 1; }
python3 "$ROOT/scripts/ci/check-release-metadata.py" --repo "$ROOT" --archive "$ARCHIVE" --sha256 "$ARCHIVE.sha256" >/dev/null || { echo "old-glibc-smoke: archive/checksum invalid" >&2; exit 1; }
tar -xzf "$ARCHIVE" -C "$T/payload" || exit 1
BIN="$T/payload/polyorch"
[ -x "$BIN" ] || { echo "old-glibc-smoke: archive binary missing" >&2; exit 1; }
fetch_pinned_bullseye_rootfs "$T/rootfs" || { echo "old-glibc-smoke: failed to fetch pinned rootfs" >&2; exit 1; }
# Measure the highest GLIBC symbol version required by this binary.
measured="$(readelf --version-info "$BIN" 2>/dev/null | grep -oE 'GLIBC_[0-9]+\.[0-9]+' | sort -Vu | tail -1 | sed 's/GLIBC_//')"
[ -n "$measured" ] || { echo "old-glibc-smoke: cannot measure GLIBC symbol baseline" >&2; exit 1; }
baseline="$(python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); print(d.get("glibcMinimum",""))' "$T/payload/release-metadata.json" 2>/dev/null || true)"
if [ -z "$baseline" ]; then
  baseline="$(python3 - "$T/payload/release-metadata.json" <<'PY'
import json,sys
m=json.load(open(sys.argv[1])); c=m.get("compatibilityBaseline") or {}
print(c.get("glibcMinimum",""))
PY
)"
fi
if [ "$baseline" != "$measured" ]; then
  echo "old-glibc-smoke: measured GLIBC baseline $measured does not match release metadata baseline '$baseline'" >&2
  exit 1
fi
libstdcxx_baseline="$(python3 - "$T/payload/release-metadata.json" <<'PY2'
import json,sys
m=json.load(open(sys.argv[1])); c=m.get("compatibilityBaseline") or {}
v=c.get("libstdcxxMinimum")
print("" if v is None else v)
PY2
)"
if [ -z "$libstdcxx_baseline" ]; then
  if readelf --dynamic "$BIN" 2>/dev/null | grep -q 'NEEDED.*libstdc++'; then
    echo "old-glibc-smoke: binary links libstdc++ but release baseline records none" >&2
    exit 1
  fi
fi
out="$(bwrap --bind "$T/rootfs" / --proc /proc --dev /dev --unshare-user --uid 0 --gid 0 \
  --ro-bind "$T/payload" /opt/polyorch --bind "$T/workspace" /workspace --chdir /workspace \
  env -i HOME=/workspace PATH=/usr/bin:/bin /opt/polyorch/polyorch --version)" || { echo "old-glibc-smoke: binary failed on pinned old-glibc image" >&2; exit 1; }
[ "$out" = "$(tr -d '[:space:]' < "$T/payload/.polyorch-version")" ] || { echo "old-glibc-smoke: version mismatch" >&2; exit 1; }
[ -x "$T/payload/pixi" ] || { echo "old-glibc-smoke: bundled pixi missing" >&2; exit 1; }
pixi_out="$(bwrap --bind "$T/rootfs" / --proc /proc --dev /dev --unshare-user --uid 0 --gid 0 \
  --ro-bind "$T/payload" /opt/polyorch --bind "$T/workspace" /workspace --chdir /workspace \
  env -i HOME=/workspace PATH=/usr/bin:/bin /opt/polyorch/pixi --version)" || { echo "old-glibc-smoke: bundled pixi failed on old-glibc image" >&2; exit 1; }
case "$pixi_out" in
  *0.87.0*) ;;
  *) echo "old-glibc-smoke: bundled pixi version mismatch: $pixi_out" >&2; exit 1 ;;
esac
bwrap --bind "$T/rootfs" / --proc /proc --dev /dev --unshare-user --uid 0 --gid 0 \
  --ro-bind "$T/payload" /opt/polyorch --bind "$T/workspace" /workspace --chdir /workspace \
  env -i HOME=/workspace PATH=/usr/bin:/bin /opt/polyorch/polyorch init /workspace/app >/dev/null || { echo "old-glibc-smoke: init failed on old-glibc image" >&2; exit 1; }
echo "old-glibc-smoke: PASS (pinned bullseye image, GLIBC baseline $measured matches release metadata)"
