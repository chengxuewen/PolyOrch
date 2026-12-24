#!/usr/bin/env bash
# test-deps-real.sh -- optional real vcpkg + Conan CMake toolchain smoke.
# Requires vcpkg, conan 2.x, cmake, ninja and C/C++ compilers on PATH (or VCPKG_BIN/
# CONAN_BIN overrides). Not part of the hermetic lanes: first run may use the network.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
POLYORCH_BIN="${POLYORCH_BIN:-$ROOT/target/debug/polyorch}"
VCPKG_BIN="${VCPKG_BIN:-$(command -v vcpkg 2>/dev/null || true)}"
CONAN_BIN="${CONAN_BIN:-$(command -v conan 2>/dev/null || true)}"

fail() { echo "test-deps-real: FAIL: $*" >&2; exit 1; }
for tool in "$POLYORCH_BIN" "$VCPKG_BIN" "$CONAN_BIN"; do
  [ -n "$tool" ] && [ -x "$tool" ] || fail "missing executable: ${tool:-<empty>}"
done
for tool in cmake ninja; do
  command -v "$tool" >/dev/null 2>&1 || fail "missing $tool on PATH"
done

export PATH="$(dirname "$VCPKG_BIN"):$(dirname "$CONAN_BIN"):$PATH"
T="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-deps-real.XXXXXX")"
trap 'rm -rf "$T"' EXIT
cp -a "$ROOT/examples/cpp-deps/." "$T/"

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

run_build cpp_vcpkg --json
run_build cpp_conan --json
[ -d "$T/.polyorch/deps/vcpkg/fmt/x64-linux" ] || fail "missing vcpkg binding triplet prefix"
[ -d "$T/.polyorch/deps/conan/zlib" ] || fail "missing Conan binding prefix"
[ -f "$T/.polyorch/deps/conan/zlib/conan_toolchain.cmake" ] || fail "missing Conan toolchain"
[ -x "$T/.polyorch/build/cpp_vcpkg/release/cpp_vcpkg_smoke" ] || fail "missing vcpkg binary"
[ -x "$T/.polyorch/build/cpp_conan/release/cpp_conan_smoke" ] || fail "missing Conan binary"
"$T/.polyorch/build/cpp_vcpkg/release/cpp_vcpkg_smoke" | grep -q 'vcpkg-fmt-ok' || fail "vcpkg binary output"
"$T/.polyorch/build/cpp_conan/release/cpp_conan_smoke" | grep -q 'conan-zlib-ok 1.3.1' || fail "Conan binary output"

run_build cpp_vcpkg --locked --json
run_build cpp_conan --locked --json
echo "test-deps-real: PASS (vcpkg fmt + Conan zlib CMake builds, distinct binding prefixes, locked rerun)"
