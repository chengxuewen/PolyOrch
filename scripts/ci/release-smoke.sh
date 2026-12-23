#!/usr/bin/env bash
# release-smoke.sh -- run core commands from the release archive in a minimal pinned rootfs
# without Rust/C compiler/Python/Node/Lua (T1B-1).
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
ARCHIVE=""
usage() { echo "usage: release-smoke.sh --archive <release.tar.gz>"; }
while [ "$#" -gt 0 ]; do
  case "$1" in
    --archive) ARCHIVE="$2"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "release-smoke: unknown argument $1" >&2; usage >&2; exit 2 ;;
  esac
done
[ -n "$ARCHIVE" ] && [ -f "$ARCHIVE" ] || { echo "release-smoke: --archive <file> required" >&2; exit 2; }
for tool in bwrap curl tar python3; do
  command -v "$tool" >/dev/null 2>&1 || { echo "release-smoke: $tool required" >&2; exit 1; }
done
# shellcheck disable=SC1091
. "$ROOT/scripts/ci/lib-pinned-rootfs.sh"
T="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-release-smoke.XXXXXX")"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/rootfs" "$T/payload" "$T/workspace"
# Validate archive structure and checksum BEFORE any extraction or network fetch.
[ -f "$ARCHIVE.sha256" ] || { echo "release-smoke: missing checksum file $ARCHIVE.sha256" >&2; exit 1; }
python3 "$ROOT/scripts/ci/check-release-metadata.py" --repo "$ROOT" --archive "$ARCHIVE" --sha256 "$ARCHIVE.sha256" >/dev/null || { echo "release-smoke: archive/checksum invalid" >&2; exit 1; }
echo "release-smoke: extracting pinned compatibility image"
fetch_pinned_bullseye_rootfs "$T/rootfs" || { echo "release-smoke: failed to fetch pinned rootfs" >&2; exit 1; }
tar -xzf "$ARCHIVE" -C "$T/payload" || { echo "release-smoke: cannot extract archive" >&2; exit 1; }
[ -x "$T/payload/polyorch" ] || { echo "release-smoke: archive binary missing" >&2; exit 1; }
for forbidden in cargo rustc cc gcc clang python3 node lua luajit pixi; do
  if bwrap --bind "$T/rootfs" / --proc /proc --dev /dev --unshare-user --uid 0 --gid 0 \
      env -i PATH=/usr/bin:/bin:/usr/local/bin sh -c "command -v $forbidden >/dev/null 2>&1"; then
    echo "release-smoke: forbidden tool present in minimal rootfs: $forbidden" >&2
    exit 1
  fi
done
run_in() {
  bwrap --bind "$T/rootfs" / --proc /proc --dev /dev --unshare-user --uid 0 --gid 0 \
    --ro-bind "$T/payload" /opt/polyorch --bind "$T/workspace" /workspace \
    --chdir /workspace \
    env -i HOME=/workspace PATH=/usr/bin:/bin \
    "$@"
}
out="$(run_in /opt/polyorch/polyorch --version)" || { echo "release-smoke: --version failed" >&2; exit 1; }
[ "$out" = "$(tr -d '[:space:]' < "$T/payload/.polyorch-version")" ] || { echo "release-smoke: version mismatch: $out" >&2; exit 1; }
pixi_out="$(run_in /opt/polyorch/pixi --version)" || { echo "release-smoke: bundled pixi --version failed" >&2; exit 1; }
case "$pixi_out" in
  *0.87.0*) ;;
  *) echo "release-smoke: bundled pixi version mismatch: $pixi_out" >&2; exit 1 ;;
esac
run_in /opt/polyorch/polyorch init /workspace/app >/dev/null 2>&1 || { echo "release-smoke: init failed" >&2; exit 1; }
run_in /opt/polyorch/polyorch --manifest /workspace/app/polyorch.toml doctor --json > "$T/doctor.json" 2> "$T/doctor.err" || {
  echo "release-smoke: doctor failed" >&2; cat "$T/doctor.err" >&2; exit 1; }
python3 - "$T/doctor.json" <<'PY' || { echo "release-smoke: doctor checks missing bundled pixi" >&2; exit 1; }
import json, sys
v = json.load(open(sys.argv[1]))
assert v.get("schemaVersion") == 1 and v.get("command") == "doctor", v
assert isinstance(v.get("diagnostics"), list), v
pixi = next(c for c in v["data"]["checks"] if c.get("name") == "pixi")
assert pixi.get("status") == "ok", pixi
assert str(pixi.get("detail", "")).startswith("bundled "), pixi
PY
run_in /opt/polyorch/polyorch --manifest /workspace/app/polyorch.toml graph --json > "$T/graph.json" 2>/dev/null || { echo "release-smoke: graph query failed" >&2; exit 1; }
if run_in /opt/polyorch/polyorch --manifest /workspace/app/polyorch.toml build missing 2>/dev/null; then
  echo "release-smoke: invalid selector unexpectedly succeeded" >&2; exit 1
fi
echo "release-smoke: PASS (minimal rootfs without Rust/C/Python/Node/Lua: --version/init/doctor/graph/error path)"
