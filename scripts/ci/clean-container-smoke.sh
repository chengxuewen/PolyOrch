#!/usr/bin/env bash
# clean-container-smoke.sh -- minimal clean-rootfs first-run bootstrap smoke (T0A-3/T0A-7).
# Uses an unprivileged bwrap mount namespace with a fresh HOME (no rustup/cargo cache)
# and a copy of the repository; downloads pinned rustup/toolchain once and builds the
# workspace. Full clean-container package-manager matrix is T1B-4.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
cd "$ROOT" || exit 2
command -v bwrap >/dev/null 2>&1 || { echo "clean-container-smoke: bwrap required" >&2; exit 1; }
T="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-clean-smoke.XXXXXX")"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/repo"
cp bootstrap.sh rust-toolchain.toml Cargo.toml Cargo.lock "$T/repo/"
cp -r crates vendor "$T/repo/"
echo "clean-container-smoke: running bootstrap in clean-rootfs sandbox (fresh HOME, no rustup/cargo cache)"
PROXY_ENV=()
for name in http_proxy https_proxy all_proxy no_proxy HTTP_PROXY HTTPS_PROXY ALL_PROXY NO_PROXY; do
  if [ -n "${!name:-}" ]; then PROXY_ENV+=("$name=${!name}"); fi
done
bwrap --ro-bind / / --tmpfs /home --dir /home/user --tmpfs /root --tmpfs /tmp \
  --proc /proc --dev /dev --bind "$T/repo" /mnt --chdir /mnt \
  env -i HOME=/home/user PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
  "${PROXY_ENV[@]}" bash ./bootstrap.sh </dev/null > "$T/smoke.log" 2>&1
rc=$?
if [ "$rc" -ne 0 ]; then
  echo "clean-container-smoke: bootstrap failed (exit $rc)" >&2
  tail -40 "$T/smoke.log" >&2
  exit 1
fi
[ -x "$T/repo/target/debug/polyorch" ] || { echo "clean-container-smoke: built binary missing" >&2; tail -30 "$T/smoke.log" >&2; exit 1; }
grep -q "bootstrap: built" "$T/smoke.log" || { echo "clean-container-smoke: built path not printed" >&2; exit 1; }
grep -q "installing missing C compiler" "$T/smoke.log" && { echo "clean-container-smoke: unexpected compiler install attempt" >&2; exit 1; }
echo "clean-container-smoke: PASS (clean HOME downloaded pinned rustup/toolchain and built target/debug/polyorch)"
