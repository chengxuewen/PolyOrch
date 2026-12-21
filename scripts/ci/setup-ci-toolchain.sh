#!/usr/bin/env bash
# setup-ci-toolchain.sh -- CI toolchain install from the pinned rustup-init values.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
cd "$ROOT"
version="$(python3 -c 'import json; print(json.load(open("scripts/ci/pins.json"))["rustup_init"]["version"])')"
sha="$(python3 -c 'import json; print(json.load(open("scripts/ci/pins.json"))["rustup_init"]["sha256"])')"
msrv="$(python3 -c 'import json; print(json.load(open("scripts/ci/pins.json"))["msrv"])')"
channel="$(python3 -c 'import json; print(json.load(open("scripts/ci/pins.json"))["rust_toolchain"])')"
url="https://static.rust-lang.org/rustup/archive/${version}/x86_64-unknown-linux-gnu/rustup-init"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
curl -fsSL -o "$tmp/rustup-init" "$url"
printf '%s  %s\n' "$sha" "$tmp/rustup-init" | sha256sum -c -
chmod +x "$tmp/rustup-init"
"$tmp/rustup-init" -y --no-modify-path --profile minimal --default-toolchain none
export PATH="$HOME/.cargo/bin:$PATH"
rustup toolchain install "$channel" --profile minimal --component rustfmt --component clippy
rustup toolchain install "$msrv" --profile minimal
