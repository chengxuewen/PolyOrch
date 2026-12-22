#!/usr/bin/env bash
# clean-container-smoke.sh -- minimal clean-container bootstrap smoke (T0A-3/T0A-7).
# Builds an isolated rootfs from the pinned debian:bullseye-slim image digest in
# scripts/ci/pins.json (extracted via registry-1.docker.io layers), provisions the
# compiler from the pinned Debian snapshot, then runs the real bootstrap.sh in that
# rootfs with a fresh HOME (no rustup/cargo visible). Full package-manager matrix is T1B-4.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
cd "$ROOT" || exit 2
for tool in bwrap curl tar python3 timeout; do
  command -v "$tool" >/dev/null 2>&1 || { echo "clean-container-smoke: $tool required" >&2; exit 1; }
done
IMAGE="$(python3 -c 'import json; print(json.load(open("scripts/ci/pins.json"))["build_image"]["ref"])')"
IMAGE_REPO="${IMAGE%%@*}"; IMAGE_REPO="${IMAGE_REPO%%:*}"; IMAGE_REPO="library/${IMAGE_REPO}"
IMAGE_DIGEST="${IMAGE#*@}"
SNAP="$(python3 -c 'import json; print(json.load(open("scripts/ci/pins.json"))["clean_container_smoke"]["apt_snapshot"])')"
T="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-clean-smoke.XXXXXX")"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/rootfs" "$T/repo"
echo "clean-container-smoke: extracting pinned $IMAGE"
TOK="$(curl -fsSL --retry 3 "https://auth.docker.io/token?service=registry.docker.io&scope=repository:${IMAGE_REPO}:pull" | python3 -c 'import json,sys; print(json.load(sys.stdin)["token"])')" || { echo "cannot obtain registry token" >&2; exit 1; }
curl -fsSL --retry 3 -H "Authorization: Bearer $TOK" \
  -H "Accept: application/vnd.docker.distribution.manifest.list.v2+json, application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.v2+json" \
  "https://registry-1.docker.io/v2/${IMAGE_REPO}/manifests/${IMAGE_DIGEST}" -o "$T/index.json" || { echo "cannot fetch image index" >&2; exit 1; }
AMD_DIGEST="$(python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); print([m["digest"] for m in d["manifests"] if m.get("platform",{}).get("os")=="linux" and m.get("platform",{}).get("architecture")=="amd64"][0])' "$T/index.json")" || exit 1
curl -fsSL --retry 3 -H "Authorization: Bearer $TOK" \
  -H "Accept: application/vnd.docker.distribution.manifest.v2+json" \
  "https://registry-1.docker.io/v2/${IMAGE_REPO}/manifests/${AMD_DIGEST}" -o "$T/manifest.json" || { echo "cannot fetch amd64 manifest" >&2; exit 1; }
mapfile -t LAYERS < <(python3 -c 'import json,sys; print("\n".join(l["digest"] for l in json.load(open(sys.argv[1]))["layers"]))' "$T/manifest.json")
for d in "${LAYERS[@]}"; do
  curl -fsSL --retry 3 -H "Authorization: Bearer $TOK" \
    "https://registry-1.docker.io/v2/${IMAGE_REPO}/blobs/$d" -o "$T/layer.tgz" || { echo "cannot fetch layer $d" >&2; exit 1; }
  tar -xzf "$T/layer.tgz" -C "$T/rootfs" || exit 1
done
cp /etc/resolv.conf "$T/rootfs/etc/resolv.conf"
cat > "$T/rootfs/etc/apt/sources.list" <<SRC
deb http://snapshot.debian.org/archive/debian/${SNAP} bullseye main
deb http://snapshot.debian.org/archive/debian-security/${SNAP} bullseye-security main
deb http://snapshot.debian.org/archive/debian/${SNAP} bullseye-updates main
SRC
PROXY_ENV=()
for name in http_proxy https_proxy all_proxy no_proxy HTTP_PROXY HTTPS_PROXY ALL_PROXY NO_PROXY; do
  if [ -n "${!name:-}" ]; then PROXY_ENV+=("$name=${!name}"); fi
done
echo "clean-container-smoke: provisioning compiler from pinned Debian snapshot ($SNAP)"
timeout 180 bwrap --bind "$T/rootfs" / --proc /proc --dev /dev --unshare-user --uid 0 --gid 0 --chdir / \
  env -i HOME=/root DEBIAN_FRONTEND=noninteractive PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
  "${PROXY_ENV[@]}" bash -c \
  'apt-get -o APT::Sandbox::User=root -o Acquire::Check-Valid-Until=false update >/root/apt.log 2>&1 && apt-get -o APT::Sandbox::User=root -o Acquire::Check-Valid-Until=false install -y --no-install-recommends gcc libc6-dev curl ca-certificates >>/root/apt.log 2>&1' \
  || { echo "clean-container-smoke: compiler provisioning failed" >&2; tail -30 "$T/rootfs/root/apt.log" >&2 2>/dev/null || true; exit 1; }
if ! bwrap --bind "$T/rootfs" / --proc /proc --dev /dev --unshare-user --uid 0 --gid 0 \
  env -i PATH=/usr/bin:/bin bash -c 'cc --version >/dev/null && ! command -v cargo >/dev/null && ! command -v rustup >/dev/null && [ ! -d /root/.cargo ]'; then
  echo "clean-container-smoke: rootfs is not clean (compiler missing or rustup/cargo leaked)" >&2; exit 1
fi
cp bootstrap.sh rust-toolchain.toml Cargo.toml Cargo.lock "$T/repo/"
cp -r crates vendor "$T/repo/"
mkdir -p "$T/rootfs/home/user"
echo "clean-container-smoke: running bootstrap in clean rootfs (fresh HOME, no rustup/cargo)"
timeout 240 bwrap --bind "$T/rootfs" / --proc /proc --dev /dev --unshare-user --uid 0 --gid 0 \
  --bind "$T/repo" /mnt --chdir /mnt \
  env -i HOME=/home/user PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
  "${PROXY_ENV[@]}" bash ./bootstrap.sh </dev/null > "$T/smoke.log" 2>&1
rc=$?
if [ "$rc" -ne 0 ]; then
  echo "clean-container-smoke: bootstrap failed (exit $rc)" >&2
  tail -40 "$T/smoke.log" >&2
  exit 1
fi
[ -x "$T/repo/target/debug/polyorch" ] || { echo "clean-container-smoke: built binary missing" >&2; tail -30 "$T/smoke.log" >&2; exit 1; }
for needle in "downloading pinned rustup-init 1.29.4" "installing pinned toolchain 1.100.1" "bootstrap: built"; do
  grep -qF "$needle" "$T/smoke.log" || { echo "clean-container-smoke: missing log line: $needle" >&2; exit 1; }
done
grep -q "installing missing C compiler" "$T/smoke.log" && { echo "clean-container-smoke: unexpected compiler install attempt" >&2; exit 1; }
echo "clean-container-smoke: rerunning bootstrap in the same clean rootfs (idempotency)"
timeout 240 bwrap --bind "$T/rootfs" / --proc /proc --dev /dev --unshare-user --uid 0 --gid 0 \
  --bind "$T/repo" /mnt --chdir /mnt \
  env -i HOME=/home/user PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
  "${PROXY_ENV[@]}" bash ./bootstrap.sh </dev/null > "$T/smoke2.log" 2>&1
rc=$?
if [ "$rc" -ne 0 ]; then
  echo "clean-container-smoke: bootstrap rerun failed (exit $rc)" >&2
  tail -40 "$T/smoke2.log" >&2
  exit 1
fi
if grep -qF "downloading pinned rustup-init" "$T/smoke2.log"; then
  echo "clean-container-smoke: rerun downloaded rustup-init again (not idempotent)" >&2; exit 1
fi
for needle in "bootstrap: built" "target/debug/polyorch"; do
  grep -qF "$needle" "$T/smoke2.log" || { echo "clean-container-smoke: rerun missing log line: $needle" >&2; exit 1; }
done
echo "clean-container-smoke: PASS (pinned image rootfs: first run + idempotent rerun, fresh HOME built target/debug/polyorch)"
