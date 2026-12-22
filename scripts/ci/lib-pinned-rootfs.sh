#!/usr/bin/env bash
# lib-pinned-rootfs.sh -- extract the pinned Linux x64 compatibility image rootfs.
# Caller sets ROOT; requires bwrap curl tar python3.
fetch_pinned_bullseye_rootfs() {
  local dest="$1"
  local image repo digest snap index amd_manifest
  image="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["build_image"]["ref"])' "$ROOT/scripts/ci/pins.json")"
  repo="${image%%@*}"; repo="${repo%%:*}"; repo="library/${repo}"
  digest="${image#*@}"
  mkdir -p "$dest"
  local tok
  tok="$(curl -fsSL --retry 3 "https://auth.docker.io/token?service=registry.docker.io&scope=repository:${repo}:pull" | python3 -c 'import json,sys; print(json.load(sys.stdin)["token"])')" || { echo "fetch rootfs: cannot obtain registry token" >&2; return 1; }
  local tmp; tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' RETURN
  curl -fsSL --retry 3 -H "Authorization: Bearer $tok" \
    -H "Accept: application/vnd.docker.distribution.manifest.list.v2+json, application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.v2+json" \
    "https://registry-1.docker.io/v2/${repo}/manifests/${digest}" -o "$tmp/index.json" || return 1
  local amd_digest
  amd_digest="$(python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); print([m["digest"] for m in d["manifests"] if m.get("platform",{}).get("os")=="linux" and m.get("platform",{}).get("architecture")=="amd64"][0])' "$tmp/index.json")" || return 1
  curl -fsSL --retry 3 -H "Authorization: Bearer $tok" \
    -H "Accept: application/vnd.docker.distribution.manifest.v2+json" \
    "https://registry-1.docker.io/v2/${repo}/manifests/${amd_digest}" -o "$tmp/manifest.json" || return 1
  mapfile -t layers < <(python3 -c 'import json,sys; print("\n".join(l["digest"] for l in json.load(open(sys.argv[1]))["layers"]))' "$tmp/manifest.json")
  local layer
  for layer in "${layers[@]}"; do
    curl -fsSL --retry 3 -H "Authorization: Bearer $tok" \
      "https://registry-1.docker.io/v2/${repo}/blobs/$layer" -o "$tmp/layer.tgz" || return 1
    tar -xzf "$tmp/layer.tgz" -C "$dest" || return 1
  done
}
