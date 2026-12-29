#!/usr/bin/env bash
# test-deps-real.sh -- optional real managed vcpkg + Conan CMake toolchain smoke.
# usage: test-deps-real.sh [vcpkg|conan|all]
# Requires conan 2.x (for the conan provider), cmake, ninja, pixi, and C/C++
# compilers on PATH (or CONAN_BIN/PIXI_BIN overrides). Not part of the hermetic
# lanes: first run may use the network.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
POLYORCH_BIN="${POLYORCH_BIN:-$ROOT/target/debug/polyorch}"
CONAN_BIN="${CONAN_BIN:-$(command -v conan 2>/dev/null || true)}"
PIXI_BIN="${PIXI_BIN:-$(command -v pixi 2>/dev/null || true)}"

usage() {
  echo "usage: test-deps-real.sh [vcpkg|conan|all]"
}

fail() { echo "test-deps-real: FAIL: $*" >&2; exit 1; }

selector="all"
if [ "$#" -gt 1 ]; then
  usage >&2
  exit 2
fi
if [ "$#" -eq 1 ]; then
  case "$1" in
    vcpkg|conan|all) selector="$1" ;;
    -h|--help) usage; exit 0 ;;
    *) echo "test-deps-real: unknown selector: $1" >&2; usage >&2; exit 2 ;;
  esac
fi
case "$selector" in
  vcpkg) providers="vcpkg" ;;
  conan) providers="conan" ;;
  all) providers="vcpkg conan" ;;
esac

[ -n "$POLYORCH_BIN" ] && [ -x "$POLYORCH_BIN" ] || fail "missing executable: ${POLYORCH_BIN:-<empty>}"
[ -n "$PIXI_BIN" ] && [ -x "$PIXI_BIN" ] || fail "missing executable: ${PIXI_BIN:-<empty>}"
for tool in cmake ninja; do
  command -v "$tool" >/dev/null 2>&1 || fail "missing $tool on PATH"
done
if [[ " $providers " == *" conan "* ]]; then
  [ -n "$CONAN_BIN" ] && [ -x "$CONAN_BIN" ] || fail "missing executable: ${CONAN_BIN:-<empty>} (required for conan selector)"
  export PATH="$(dirname "$CONAN_BIN"):$PATH"
fi
export PATH="$(dirname "$PIXI_BIN"):$PATH"

T="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-deps-real.XXXXXX")"
trap 'rm -rf "$T"' EXIT
cp -a "$ROOT/examples/dependencies/." "$T/"
# Smoke starts from a fresh local-state workspace; never reuse developer state.
rm -rf "$T/.polyorch" "$T/.pixi"

if [[ " $providers " == *" vcpkg "* ]]; then
  # Ensure the pinned managed vcpkg bundle is available; default install may use network.
  if ! "$POLYORCH_BIN" tool verify vcpkg@2026-11-30 --json >"$T/tool-verify.json" 2>"$T/tool-verify.err"; then
    "$POLYORCH_BIN" tool install vcpkg@2026-11-30 --json >"$T/tool-install.json" 2>"$T/tool-install.err" \
      || { tail -20 "$T/tool-install.json" >&2 || true; tail -20 "$T/tool-install.err" >&2 || true; fail "managed vcpkg install failed"; }
  fi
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

run_pack() {
  local target="$1"
  shift
  local out="$T/${target}-pack.jsonl"
  if ! "$POLYORCH_BIN" --manifest "$T/polyorch.toml" pack "target:$target" "$@" >"$out" 2>"$T/${target}-pack.err"; then
    tail -20 "$out" >&2 || true
    tail -20 "$T/${target}-pack.err" >&2 || true
    fail "$target pack $* failed"
  fi
  grep -q '"status":"success"' "$out" || fail "$target pack did not finish successfully"
}

run_install_default() {
  local target="$1"
  shift
  local out="$T/${target}-install-default.jsonl"
  if ! "$POLYORCH_BIN" --manifest "$T/polyorch.toml" install "target:$target" "$@" >"$out" 2>"$T/${target}-install-default.err"; then
    tail -20 "$out" >&2 || true
    tail -20 "$T/${target}-install-default.err" >&2 || true
    fail "$target default-prefix install $* failed"
  fi
  grep -q '"status":"success"' "$out" || fail "$target default-prefix install did not finish successfully"
}

run_install_ok() {
  local target="$1"
  local prefix="$2"
  shift 2
  local out="$T/${target}-install.jsonl"
  if ! "$POLYORCH_BIN" --manifest "$T/polyorch.toml" install "target:$target" --prefix "$prefix" "$@" >"$out" 2>"$T/${target}-install.err"; then
    tail -20 "$out" >&2 || true
    tail -20 "$T/${target}-install.err" >&2 || true
    fail "$target install $prefix $* failed"
  fi
  grep -q '"status":"success"' "$out" || fail "$target install did not finish successfully"
}

verify_target_sdk_and_install() {
  local target="$1"
  local prefix="dist/install/$target"
  local header="$2"
  shift 2
  run_pack "$target" --json
  [ -f "$T/.polyorch/build/$target/release/install/sdk-manifest.json" ] || fail "$target pack missing sdk-manifest.json"
  run_install_default "$target" --json
  run_install_ok "$target" "$prefix" --json
  for rel in "$@"; do
    [ -f "$T/$prefix/$rel" ] || fail "$target install missing $prefix/$rel"
  done
  find "$T/.polyorch/state/installs" -maxdepth 1 -name '*.json' | grep -q . || fail "$target install missing ownership ledger"
  printf 'tampered' > "$T/$prefix/$header"
  local out="$T/${target}-replace-required.jsonl"
  if "$POLYORCH_BIN" --manifest "$T/polyorch.toml" install "target:$target" --json >"$out" 2>"$T/${target}-replace-required.err"; then
    fail "$target modified install prefix unexpectedly succeeded"
  fi
  grep -q 'POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED' "$out" || fail "$target modified install missing replace-required diagnostic"
  [ "$(cat "$T/$prefix/$header")" = "tampered" ] || fail "$target modified install changed prefix on refusal"
  run_install_default "$target" --replace --json
  [ "$(cat "$T/$prefix/$header")" != "tampered" ] || fail "$target --replace did not restore installed header"
  [ -x "$T/$prefix/bin/$target" ] || fail "$target install missing executable bin/$target"
}

run_vcpkg() {
  # Default pixi toolchain environment (shared Pixi env + managed vcpkg).
  run_deps_install --json fmt
  run_build vcpkg_smoke --json
  [ -d "$T/.polyorch/deps/vcpkg/fmt/pixi/x64-linux" ] || fail "missing vcpkg pixi triplet prefix"
  [ -d "$T/.polyorch/cache/vcpkg/fmt/pixi/buildtrees" ] || fail "missing vcpkg pixi buildtrees"
  [ -d "$T/.polyorch/cache/vcpkg/fmt/pixi/packages" ] || fail "missing vcpkg pixi packages"
  [ -x "$T/.polyorch/build/vcpkg_smoke/release/vcpkg_smoke" ] || fail "missing vcpkg binary"
  "$T/.polyorch/build/vcpkg_smoke/release/vcpkg_smoke" | grep -q 'vcpkg-fmt-ok' || fail "vcpkg binary output"
  run_build vcpkg_smoke --locked --json
  run_build vcpkg_smoke --frozen --json
  verify_target_sdk_and_install vcpkg_smoke include/vcpkg_smoke.h \
    include/vcpkg_smoke.h lib/libvcpkg_smoke.a lib/cmake/vcpkg_smoke/vcpkg_smokeConfig.cmake \
    lib/pkgconfig/vcpkg_smoke.pc share/licenses/LICENSE

  # Explicit system toolchain override (host CMake/compiler; non-hermetic).
  run_build vcpkg_smoke --env system --toolchain system --json
  [ -d "$T/.polyorch/deps/vcpkg/fmt/system/x64-linux" ] || fail "missing vcpkg system triplet prefix"
  [ -d "$T/.polyorch/cache/vcpkg/fmt/system/buildtrees" ] || fail "missing vcpkg system buildtrees"
  "$T/.polyorch/build/vcpkg_smoke/release/vcpkg_smoke" | grep -q 'vcpkg-fmt-ok' || fail "system vcpkg binary output"
  run_build vcpkg_smoke --env system --toolchain system --locked --json
}

run_conan() {
  # Default pixi toolchain environment (shared Pixi env Conan/CMake/compiler).
  run_deps_install --json zlib
  run_build conan_smoke --json
  [ -d "$T/.polyorch/deps/conan/zlib/pixi" ] || fail "missing Conan pixi binding prefix"
  [ -f "$T/.polyorch/deps/conan/zlib/pixi/conan_toolchain.cmake" ] || fail "missing pixi Conan toolchain"
  [ -d "$T/.polyorch/conan-home/zlib/pixi" ] || fail "missing workspace-local pixi Conan home"
  [ -x "$T/.polyorch/build/conan_smoke/release/conan_smoke" ] || fail "missing Conan binary"
  "$T/.polyorch/build/conan_smoke/release/conan_smoke" | grep -q 'conan-zlib-ok 1.3.1' || fail "Conan binary output"
  run_build conan_smoke --locked --json
  run_build conan_smoke --frozen --json
  verify_target_sdk_and_install conan_smoke include/conan_smoke.h \
    include/conan_smoke.h lib/libconan_smoke.a lib/cmake/conan_smoke/conan_smokeConfig.cmake \
    lib/pkgconfig/conan_smoke.pc share/licenses/LICENSE

  # Explicit system toolchain override (host Conan/CMake/compiler; non-hermetic).
  run_build conan_smoke --env system --toolchain system --json
  [ -d "$T/.polyorch/deps/conan/zlib/system" ] || fail "missing Conan system binding prefix"
  [ -f "$T/.polyorch/deps/conan/zlib/system/conan_toolchain.cmake" ] || fail "missing system Conan toolchain"
  "$T/.polyorch/build/conan_smoke/release/conan_smoke" | grep -q 'conan-zlib-ok 1.3.1' || fail "system Conan binary output"
  run_build conan_smoke --env system --toolchain system --locked --json
}

for provider in $providers; do
  case "$provider" in
    vcpkg) run_vcpkg ;;
    conan) run_conan ;;
  esac
done

if [ "$providers" = "vcpkg conan" ]; then
  bundle_prefix="dist/install/dependencies"
  if ! "$POLYORCH_BIN" --manifest "$T/polyorch.toml" pack bundle:dependencies --json >"$T/bundle-pack.jsonl" 2>"$T/bundle-pack.err"; then
    tail -20 "$T/bundle-pack.jsonl" >&2 || true
    tail -20 "$T/bundle-pack.err" >&2 || true
    fail "bundle:dependencies pack failed"
  fi
  grep -q '"status":"success"' "$T/bundle-pack.jsonl" || fail "bundle:dependencies pack did not finish successfully"
  grep -q '"layout": "isolated"' "$T/.polyorch/bundles/dependencies/sdk-manifest.json" || fail "bundle manifest is not isolated"
  for pass in 1 2; do
    if ! "$POLYORCH_BIN" --manifest "$T/polyorch.toml" install bundle:dependencies --prefix "$bundle_prefix" --json >"$T/bundle-install.jsonl" 2>"$T/bundle-install.err"; then
      tail -20 "$T/bundle-install.jsonl" >&2 || true
      tail -20 "$T/bundle-install.err" >&2 || true
      fail "bundle:dependencies install pass $pass failed"
    fi
    grep -q '"status":"success"' "$T/bundle-install.jsonl" || fail "bundle:dependencies install pass $pass did not finish successfully"
  done
  for member in vcpkg_smoke conan_smoke; do
    [ -f "$T/$bundle_prefix/$member/include/$member.h" ] || fail "bundle install missing $member header"
    [ -f "$T/$bundle_prefix/$member/share/licenses/LICENSE" ] || fail "bundle install missing $member license"
  done
  if cmp -s "$T/$bundle_prefix/vcpkg_smoke/share/licenses/LICENSE" "$T/$bundle_prefix/conan_smoke/share/licenses/LICENSE"; then
    fail "bundle isolated member licenses unexpectedly identical"
  fi
fi

"$POLYORCH_BIN" --manifest "$T/polyorch.toml" doctor --json >"$T/doctor.json" 2>"$T/doctor.err" \
  || { tail -20 "$T/doctor.json" >&2 || true; tail -20 "$T/doctor.err" >&2 || true; fail "doctor (default pixi) failed"; }
if [[ " $providers " == *" vcpkg "* ]]; then
  grep -q '"toolSource":"managed"' "$T/doctor.json" || fail "doctor missing managed tool source"
fi
if [[ " $providers " == *" conan "* ]]; then
  grep -q '"toolSource":"toolchain"' "$T/doctor.json" || fail "doctor missing toolchain tool source"
fi
grep -q '"toolchainOverride":true' "$T/doctor.json" || fail "doctor missing toolchain override marker"
echo "test-deps-real: PASS (selectors=$providers default pixi + explicit system override, locked/frozen, deps install, doctor, real SDK pack/install default-prefix/repeat/modified/--replace, isolated bundle all)"
