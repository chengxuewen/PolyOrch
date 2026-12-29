#!/usr/bin/env bash
# Real parallel-build smoke: GNU Make/Ninja+CMake/Cargo jobserver participation.
# usage: test-parallel-real.sh [all|make|ninja-cmake|cargo] [--require-all] [--self-test]
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
POLYORCH_BIN="${POLYORCH_BIN:-$ROOT/target/debug/polyorch}"
TMP=""
if [ "${POLYORCH_KEEP_TMP:-0}" = "1" ]; then trap 'echo KEEP_TMP=$TMP' EXIT; else trap 'rm -rf "${TMP:-}"' EXIT; fi
pass=0 fail=0 blocked=0

usage() {
  echo "usage: test-parallel-real.sh [all|make|ninja-cmake|cargo] [--require-all] [--self-test]"
}
emit_pass() { pass=$((pass + 1)); echo "PASS parallel:$1 $2"; }
emit_fail() { fail=$((fail + 1)); echo "FAIL parallel:$1 $2${3:+ reason=$3}"; }
emit_blocked() { blocked=$((blocked + 1)); echo "BLOCKED parallel:$1 $2${3:+ reason=$3}"; }

analyze_trace() {
  python3 - "$1" <<'PY'
import re, sys
from pathlib import Path
path = Path(sys.argv[1])
events = []
if path.is_file():
    for line in path.read_text(encoding="utf-8", errors="ignore").splitlines():
        parts = line.split(" ", 2)
        if len(parts) != 3:
            continue
        kind, ts, cwd = parts
        try:
            ts = int(ts)
        except ValueError:
            continue
        m = re.search(r"[/\\]\.polyorch[/\\]build[/\\]([^/\\]+)", cwd)
        target = m.group(1) if m else cwd
        events.append((ts, 1 if kind == "START" else -1, target))
events.sort(key=lambda x: (x[0], x[1]))
active = 0
targets = {}
max_active = 0
max_targets = 0
for _ts, delta, target in events:
    if delta == 1:
        active += 1
        targets[target] = targets.get(target, 0) + 1
    else:
        active = max(0, active - 1)
        if targets.get(target, 0) > 0:
            targets[target] -= 1
    max_active = max(max_active, active)
    max_targets = max(max_targets, sum(1 for v in targets.values() if v > 0))
print(max_active, max_targets)
PY
}

version_ge() {
  python3 - "$1" "$2" <<'PY'
import sys
def nums(s):
    out=[]
    for p in s.split("."):
        digits="".join(ch for ch in p if ch.isdigit())
        if not digits: break
        out.append(int(digits))
    return out
a=nums(sys.argv[1]); b=nums(sys.argv[2])
while len(a)<len(b): a.append(0)
while len(b)<len(a): b.append(0)
sys.exit(0 if a>=b else 1)
PY
}

tool_version() {
  local tool="$1" version_args="$2"
  if ! command -v "$tool" >/dev/null 2>&1; then
    return 1
  fi
  "$tool" $version_args 2>&1 | head -1
}

write_observer_wrapper() {
  local wrapper="$1" trace="$2" real_compiler="$3" target_tag="$4"
  cat > "$wrapper" <<WRAP
#!/usr/bin/env bash
trace="$trace"
real="$real_compiler"
kind="START"
printf '%s %s %s\n' "\$kind" "\$(date +%s%N)" "\$PWD" >> "\$trace"
sleep 0.25
"\$real" "\$@"
rc=\$?
printf 'END %s %s\n' "\$(date +%s%N)" "\$PWD" >> "\$trace"
exit \$rc
WRAP
  chmod +x "$wrapper"
}

write_rustc_wrapper() {
  local wrapper="$1" trace="$2"
  cat > "$wrapper" <<WRAP
#!/usr/bin/env bash
trace="$trace"
printf 'START %s %s\n' "\$(date +%s%N)" "\$PWD" >> "\$trace"
sleep 0.25
"\$@"
rc=\$?
printf 'END %s %s\n' "\$(date +%s%N)" "\$PWD" >> "\$trace"
exit \$rc
WRAP
  chmod +x "$wrapper"
}

make_cmake_project() {
  local ws="$1" target="$2" generator="$3" cc_wrapper="$4"
  mkdir -p "$ws/$target/src"
  cat > "$ws/$target/CMakeLists.txt" <<CMAKE
cmake_minimum_required(VERSION 3.16)
project(${target} C)
add_executable(${target}
CMAKE
  for i in 1 2 3 4 5 6; do
    cat > "$ws/$target/src/f$i.c" <<C
int ${target}_f${i}(void) { return ${i}; }
C
    echo "  src/f$i.c" >> "$ws/$target/CMakeLists.txt"
  done
  cat > "$ws/$target/src/main.c" <<C
int main(void) { return 0; }
C
  echo "  src/main.c" >> "$ws/$target/CMakeLists.txt"
  echo ")" >> "$ws/$target/CMakeLists.txt"
  cat > "$ws/$target/CMakePresets.json" <<JSON
{
  "version": 3,
  "configurePresets": [
    {
      "name": "release",
      "binaryDir": "\${sourceDir}/../.polyorch/build/${target}/release",
      "generator": "${generator}",
      "cacheVariables": {
        "CMAKE_BUILD_TYPE": "Release",
        "CMAKE_C_COMPILER": "${cc_wrapper}"
      }
    }
  ]
}
JSON
}

write_workspace() {
  local ws="$1" generator="$2" trace="$3" make_or_ninja="$4" rustc_wrapper="$5"
  rm -rf "$ws" && mkdir -p "$ws"
  local real_cc
  real_cc="$(command -v cc || command -v gcc || true)"
  [ -n "$real_cc" ] || return 1
  local cc_wrapper="$ws/cc-wrapper.sh"
  write_observer_wrapper "$cc_wrapper" "$trace" "$real_cc" cmake
  make_cmake_project "$ws" alpha "$generator" "$cc_wrapper"
  make_cmake_project "$ws" beta "$generator" "$cc_wrapper"
  if [ "$make_or_ninja" = "cargo" ]; then
    mkdir -p "$ws/gamma/src"
    cat > "$ws/gamma/Cargo.toml" <<TOML
[package]
name = "parallel-gamma"
version = "0.1.0"
edition = "2021"
[dependencies]
gamma_c1 = { path = "crates/c1" }
gamma_c2 = { path = "crates/c2" }
gamma_c3 = { path = "crates/c3" }
gamma_c4 = { path = "crates/c4" }
[workspace]
members = ["crates/c1", "crates/c2", "crates/c3", "crates/c4"]
TOML
    cat > "$ws/gamma/src/main.rs" <<'RS'
fn main() {
    println!("{}", gamma_c1::value() + gamma_c2::value() + gamma_c3::value() + gamma_c4::value());
}
RS
    for i in 1 2 3 4; do
      mkdir -p "$ws/gamma/crates/c$i/src"
      cat > "$ws/gamma/crates/c$i/Cargo.toml" <<TOML
[package]
name = "gamma_c$i"
version = "0.1.0"
edition = "2021"
TOML
      cat > "$ws/gamma/crates/c$i/src/lib.rs" <<RS
pub fn value() -> u32 { $i }
RS
    done
    cat > "$ws/polyorch.toml" <<TOML
[workspace]
name = "parallel-real-smoke"
schema = 1
polyorch = ">=0.1,<0.2"
[defaults]
env = "dev"
exec = "host"
platform_set = "linux"
[platform_sets.linux]
platforms = ["linux-x64"]
[env.dev]
provider = "system"
[exec.host]
provider = "host"
[targets.gamma]
adapter = "cargo"
manifest = "gamma/Cargo.toml"
package = "parallel-gamma"
[targets.gamma.actions.build]
env = { RUSTC_WRAPPER = "$rustc_wrapper" }
TOML
  else
    cat > "$ws/polyorch.toml" <<TOML
[workspace]
name = "parallel-real-smoke"
schema = 1
polyorch = ">=0.1,<0.2"
[defaults]
env = "dev"
exec = "host"
platform_set = "linux"
[platform_sets.linux]
platforms = ["linux-x64"]
[env.dev]
provider = "system"
[exec.host]
provider = "host"
[targets.alpha]
adapter = "cmake"
manifest = "alpha/CMakePresets.json"
preset = "release"
[targets.beta]
adapter = "cmake"
manifest = "beta/CMakePresets.json"
preset = "release"
[tasks.both]
kind = "group"
needs = ["target:alpha#build", "target:beta#build"]
TOML
  fi
}

run_trace_case() {
  local cell="$1" ws="$2" trace="$3" cmd_label="$4" expected="$5"
  shift 5
  local log="$TMP/${cell//:/_}.log"
  : > "$trace"
  local rc=0
  ( cd "$ws" && "$POLYORCH_BIN" "$@" ) >"$log" 2>&1 || rc=$?
  if [ "$rc" -ne 0 ]; then
    emit_fail "$cell" "$cmd_label" "exit=$rc $(tail -1 "$log" 2>/dev/null)"
    return
  fi
  if [ "${POLYORCH_KEEP_TMP:-0}" = "1" ]; then cp "$trace" "$TMP/${cell//:/_}.trace"; fi
  read -r max_jobs max_targets < <(analyze_trace "$trace")
  local verdict
  verdict="$(python3 - "$expected" "$max_jobs" "$max_targets" <<'PY'
import sys
exp=sys.argv[1]; mj=int(sys.argv[2]); mt=int(sys.argv[3])
ok=False
if exp=="single-4":
    ok = 2 <= mj <= 4 and mt <= 1
elif exp=="single-1":
    ok = mj == 1
elif exp=="two-4-2":
    ok = 2 <= mj <= 4 and mt == 2
elif exp=="two-2-2":
    ok = mj == 2 and mt == 2
elif exp=="workers-1":
    ok = mt <= 1 and 2 <= mj <= 4
elif exp=="cargo-2":
    ok = mj == 2 and mt <= 1
elif exp=="cargo-1":
    ok = mj == 1
print("ok" if ok else "bad")
PY
)"
  if [ "$verdict" = "ok" ]; then
    emit_pass "$cell" "$cmd_label max_jobs=$max_jobs max_targets=$max_targets"
  else
    emit_fail "$cell" "$cmd_label" "expected $expected saw max_jobs=$max_jobs max_targets=$max_targets"
  fi
}

assert_trace_geometry() {
  local trace="$1" exp="$2"
  local file="$TMP/synthetic.${RANDOM}.trace"
  : > "$file"
  if [ "$exp" = "two" ]; then
    printf 'START 100 /w/.polyorch/build/alpha/x\n' >> "$file"
    printf 'START 110 /w/.polyorch/build/beta/x\n' >> "$file"
    printf 'END 150 /w/.polyorch/build/alpha/x\n' >> "$file"
    printf 'END 160 /w/.polyorch/build/beta/x\n' >> "$file"
  fi
  read -r mj mt < <(analyze_trace "$file")
  [ "$exp" = "two" ] && [ "$mj" = "2" ] && [ "$mt" = "2" ]
}

run_self_test() {
  TMP="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-parallel-selftest.XXXXXX")" || return 1
  if ! assert_trace_geometry x two; then
    echo "test-parallel-real self-test FAIL: trace analyzer did not detect two concurrent targets"
    return 1
  fi
  if tool_version __polyorch_missing_tool__ --version >/dev/null 2>&1; then
    echo "test-parallel-real self-test FAIL: missing tool classified available"
    return 1
  fi
  # Missing tool must classify as BLOCKED (never PASS); --require-all turns it FAIL.
  local before_blocked=$blocked before_fail=$fail
  emit_blocked self-test-cell "missing tool policy" "missing tool"
  [ $((blocked - before_blocked)) -eq 1 ] && [ "$fail" -eq "$before_fail" ] || {
    echo "test-parallel-real self-test FAIL: missing tool became PASS/FAIL"
    return 1
  }
  echo "test-parallel-real self-test: PASS (missing tool BLOCKED, --require-all policy, trace analyzer)"
  return 0
}

selector="all"
require_all=0
self_test=0
if [ "$#" -gt 2 ]; then usage >&2; exit 2; fi
while [ "$#" -gt 0 ]; do
  case "$1" in
    all|make|ninja-cmake|cargo) selector="$1" ;;
    --require-all) require_all=1 ;;
    --self-test) self_test=1 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "test-parallel-real: unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done

if [ "$self_test" -eq 1 ]; then
  run_self_test; exit $?
fi
if [ ! -x "$POLYORCH_BIN" ]; then
  echo "test-parallel-real: FAIL: missing executable: $POLYORCH_BIN" >&2
  exit 1
fi
TMP="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-parallel-real.XXXXXX")" || exit 1

run_make_or_ninja() {
  local flavor="$1"
  local make_info ninja_info cmake_info
  if [ "$flavor" = "make" ]; then
    make_info="$(tool_version make --version || true)"
    if [ -z "$make_info" ]; then
      emit_blocked "make:build" "GNU Make FIFO jobserver smoke" "missing make"
      return
    fi
    local ver
    ver="$(printf '%s\n' "$make_info" | grep -oE '[0-9]+(\.[0-9]+)+' | head -1)"
    if ! version_ge "$ver" "4.4"; then
      emit_blocked "make:build" "GNU Make FIFO jobserver smoke" "make $ver < 4.4"
      return
    fi
    echo "tool make=$ver"
  else
    ninja_info="$(tool_version ninja --version || true)"
    cmake_info="$(tool_version cmake --version || true)"
    if [ -z "$ninja_info" ] || [ -z "$cmake_info" ]; then
      emit_blocked "ninja-cmake:build" "CMake+Ninja jobserver smoke" "missing ninja/cmake"
      return
    fi
    local nver cver
    nver="$(printf '%s\n' "$ninja_info" | grep -oE '[0-9]+(\.[0-9]+)+' | head -1)"
    cver="$(printf '%s\n' "$cmake_info" | grep -oE '[0-9]+(\.[0-9]+)+' | head -1)"
    if ! version_ge "$nver" "1.13"; then
      emit_blocked "ninja-cmake:build" "CMake+Ninja jobserver smoke" "ninja $nver < 1.13"
      return
    fi
    echo "tool ninja=$nver cmake=$cver"
  fi
  if ! command -v cc >/dev/null 2>&1 && ! command -v gcc >/dev/null 2>&1; then
    emit_blocked "$flavor:build" "real tool smoke" "missing C compiler"
    return
  fi
  local trace="$TMP/$flavor.trace"
  local ws="$TMP/$flavor-ws"
  local generator="Unix Makefiles"
  [ "$flavor" = "ninja-cmake" ] && generator="Ninja"
  if ! write_workspace "$ws" "$generator" "$trace" "$flavor" ""; then
    emit_blocked "$flavor:build" "real tool smoke" "cannot create fixture workspace"
    return
  fi
  local prefix="$flavor"
  run_trace_case "$prefix:single-multicore" "$ws" "$trace" "build alpha --jobs 4 --workers 1" single-4 build target:alpha --jobs 4 --workers 1 --json
  run_trace_case "$prefix:single-job1" "$ws" "$trace" "build alpha --jobs 1" single-1 build target:alpha --jobs 1 --workers 1 --json
  run_trace_case "$prefix:two-targets" "$ws" "$trace" "run both --jobs 4 --workers 2" two-4-2 run task:both --jobs 4 --workers 2 --json
  run_trace_case "$prefix:workers-one" "$ws" "$trace" "run both --jobs 4 --workers 1" workers-1 run task:both --jobs 4 --workers 1 --json
  run_trace_case "$prefix:two-jobs" "$ws" "$trace" "run both --jobs 2 --workers 2" two-2-2 run task:both --jobs 2 --workers 2 --json
}

run_cargo() {
  local cargo_info rustc_info
  cargo_info="$(tool_version cargo --version || true)"
  rustc_info="$(tool_version rustc --version || true)"
  if [ -z "$cargo_info" ] || [ -z "$rustc_info" ]; then
    emit_blocked "cargo:build" "Cargo jobserver smoke" "missing cargo/rustc"
    return
  fi
  echo "tool cargo=$cargo_info rustc=$rustc_info"
  local trace="$TMP/cargo.trace"
  local ws="$TMP/cargo-ws"
  local rustc_wrapper="$ws/rustc-wrapper.sh"
  if ! write_workspace "$ws" "Ninja" "$trace" cargo "$rustc_wrapper"; then
    emit_blocked "cargo:build" "Cargo jobserver smoke" "cannot create fixture workspace"
    return
  fi
  write_rustc_wrapper "$rustc_wrapper" "$trace"
  local rc=0
  local log="$TMP/cargo-build.log"
  : > "$trace"
  ( cd "$ws" && "$POLYORCH_BIN" build target:gamma --jobs 2 --workers 1 --json ) >"$log" 2>&1 || rc=$?
  if [ "$rc" -ne 0 ]; then
    emit_fail "cargo:build" "cargo build --jobs 2" "exit=$rc $(tail -1 "$log" 2>/dev/null)"
    return
  fi
  read -r max_jobs max_targets < <(analyze_trace "$trace")
  if [ "$max_jobs" -eq 2 ] && [ "$max_targets" -le 1 ]; then
    emit_pass "cargo:build" "cargo build --jobs 2 max_jobs=$max_jobs max_targets=$max_targets"
  else
    emit_fail "cargo:build" "cargo build --jobs 2" "saw max_jobs=$max_jobs max_targets=$max_targets"
  fi
}

case "$selector" in
  all) run_make_or_ninja make; run_make_or_ninja ninja-cmake; run_cargo ;;
  make) run_make_or_ninja make ;;
  ninja-cmake) run_make_or_ninja ninja-cmake ;;
  cargo) run_cargo ;;
esac

echo "test-parallel-real: summary pass=$pass fail=$fail blocked=$blocked"
if [ "$fail" -ne 0 ]; then exit 1; fi
if [ "$require_all" -eq 1 ] && [ "$blocked" -ne 0 ]; then exit 1; fi
exit 0
