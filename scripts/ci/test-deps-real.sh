#!/usr/bin/env bash
# test-deps-real.sh -- optional real managed vcpkg + Conan CMake toolchain smoke.
# Requires conan 2.x, cmake, ninja, pixi, and C/C++ compilers on PATH (or CONAN_BIN/
# PIXI_BIN overrides). Not part of the hermetic lanes: first run may use the network.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
POLYORCH_BIN="${POLYORCH_BIN:-$ROOT/target/debug/polyorch}"
CONAN_BIN="${CONAN_BIN:-$(command -v conan 2>/dev/null || true)}"
PIXI_BIN="${PIXI_BIN:-$(command -v pixi 2>/dev/null || true)}"

fail() { echo "test-deps-real: FAIL: $*" >&2; exit 1; }
for tool in "$POLYORCH_BIN" "$CONAN_BIN" "$PIXI_BIN"; do
  [ -n "$tool" ] && [ -x "$tool" ] || fail "missing executable: ${tool:-<empty>}"
done
for tool in cmake ninja; do
  command -v "$tool" >/dev/null 2>&1 || fail "missing $tool on PATH"
done

export PATH="$(dirname "$CONAN_BIN"):$(dirname "$PIXI_BIN"):$PATH"
T="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-deps-real.XXXXXX")"
trap 'rm -rf "$T"' EXIT
cp -a "$ROOT/examples/cpp-deps/." "$T/"
# Smoke starts from a fresh local-state workspace; never reuse developer state.
rm -rf "$T/.polyorch" "$T/.pixi"

# Ensure the pinned managed vcpkg bundle is available; default install may use network.
if ! "$POLYORCH_BIN" tool verify vcpkg@2026-11-30 --json >"$T/tool-verify.json" 2>"$T/tool-verify.err"; then
  "$POLYORCH_BIN" tool install vcpkg@2026-11-30 --json >"$T/tool-install.json" 2>"$T/tool-install.err" \
    || { tail -20 "$T/tool-install.json" >&2 || true; tail -20 "$T/tool-install.err" >&2 || true; fail "managed vcpkg install failed"; }
fi

run_build() {
  local target="$1"
  shift
  local out="$T/${target}.jsonl"
  if ! "$POLYORCH_BIN" --manifest "$T/polyorch.toml" build "target:$target" "$@" >"$out" 2>"$T/${target}.err"; then
    tail -20 "$out" >&2 || true
    tail -20 "$T/${target}.err" >&2 || true
    fail "$target build $* failed"
  fi
  grep -q '"status":"success"' "$out" || fail "$target did not finish successfully"
}

run_deps_install() {
  local out="$T/deps-install.jsonl"
  if ! "$POLYORCH_BIN" --manifest "$T/polyorch.toml" deps install "$@" >"$out" 2>"$T/deps-install.err"; then
    tail -20 "$out" >&2 || true
    tail -20 "$T/deps-install.err" >&2 || true
    fail "deps install $* failed"
  fi
  grep -q '"status":"success"' "$out" || fail "deps install did not finish successfully"
}

# Default system toolchain (managed vcpkg + host Conan/CMake/compiler).
run_build cpp_vcpkg --json
run_build cpp_conan --json
[ -d "$T/.polyorch/deps/vcpkg/fmt/system/x64-linux" ] || fail "missing vcpkg system triplet prefix"
[ -d "$T/.polyorch/deps/conan/zlib/system" ] || fail "missing Conan system binding prefix"
[ -f "$T/.polyorch/deps/conan/zlib/system/conan_toolchain.cmake" ] || fail "missing system Conan toolchain"
[ -d "$T/.polyorch/cache/vcpkg/fmt/system/buildtrees" ] || fail "missing vcpkg system buildtrees"
[ -d "$T/.polyorch/cache/vcpkg/fmt/system/packages" ] || fail "missing vcpkg system packages"
[ -x "$T/.polyorch/build/cpp_vcpkg/release/cpp_vcpkg_smoke" ] || fail "missing vcpkg binary"
[ -x "$T/.polyorch/build/cpp_conan/release/cpp_conan_smoke" ] || fail "missing Conan binary"
"$T/.polyorch/build/cpp_vcpkg/release/cpp_vcpkg_smoke" | grep -q 'vcpkg-fmt-ok' || fail "vcpkg binary output"
"$T/.polyorch/build/cpp_conan/release/cpp_conan_smoke" | grep -q 'conan-zlib-ok 1.3.1' || fail "Conan binary output"

run_build cpp_vcpkg --locked --json
run_build cpp_conan --locked --json

# Pixi toolchain switch: Conan/CMake/compiler come from the declared Pixi env.
run_deps_install --env pixi --toolchain pixi --json
run_build cpp_vcpkg --env pixi --toolchain pixi --json
run_build cpp_conan --env pixi --toolchain pixi --json
"$T/.polyorch/build/cpp_vcpkg/release/cpp_vcpkg_smoke" | grep -q 'vcpkg-fmt-ok' || fail "pixi vcpkg binary output"
"$T/.polyorch/build/cpp_conan/release/cpp_conan_smoke" | grep -q 'conan-zlib-ok 1.3.1' || fail "pixi Conan binary output"
[ -d "$T/.polyorch/deps/vcpkg/fmt/pixi/x64-linux" ] || fail "missing vcpkg pixi triplet prefix"
[ -d "$T/.polyorch/conan-home/zlib/pixi" ] || fail "missing workspace-local pixi Conan home"
[ -f "$T/.polyorch/deps/conan/zlib/pixi/conan_toolchain.cmake" ] || fail "missing pixi Conan toolchain"
[ -d "$T/.polyorch/cache/vcpkg/fmt/pixi/buildtrees" ] || fail "missing vcpkg pixi buildtrees"

# Frozen verifies existing Pixi env/tool/prefix/profile state without tool calls.
run_build cpp_vcpkg --env pixi --toolchain pixi --frozen --json
run_build cpp_conan --env pixi --toolchain pixi --frozen --json

"$POLYORCH_BIN" --manifest "$T/polyorch.toml" doctor --env pixi --toolchain pixi --json >"$T/doctor.json" 2>"$T/doctor.err" \
  || { tail -20 "$T/doctor.json" >&2 || true; tail -20 "$T/doctor.err" >&2 || true; fail "doctor --env pixi --toolchain pixi failed"; }
grep -q '"toolSource":"managed"' "$T/doctor.json" || fail "doctor missing managed tool source"
grep -q '"toolSource":"toolchain"' "$T/doctor.json" || fail "doctor missing toolchain tool source"
grep -q '"toolchainOverride":true' "$T/doctor.json" || fail "doctor missing toolchain override marker"
echo "test-deps-real: PASS (managed vcpkg + Conan system/pixi toolchains, locked/frozen, deps install, doctor)"
