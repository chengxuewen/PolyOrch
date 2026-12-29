#!/usr/bin/env bash
# test-examples-real.sh -- optional real-tool example smoke with explicit
# PASS/FAIL/BLOCKED policy. Not part of the hermetic lanes; may use network on
# first run. Missing tools or blocked state are reported separately and never
# counted as PASS.
# usage: test-examples-real.sh [tutorial|dependencies|bindings|self|all] [--require-all] [--self-test]
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
POLYORCH_BIN="${POLYORCH_BIN:-$ROOT/target/debug/polyorch}"
selftest_tmp=""

usage() {
  echo "usage: test-examples-real.sh [tutorial|dependencies|bindings|self|all] [--require-all] [--self-test]"
}

tool_available() {
  local name="$1"
  local path="${POLYORCH_REAL_TOOL_PATH:-$PATH}"
  local dir
  local old_ifs="$IFS"
  IFS=':'
  for dir in $path; do
    if [ -n "$dir" ] && [ -x "$dir/$name" ]; then
      IFS="$old_ifs"
      return 0
    fi
  done
  IFS="$old_ifs"
  return 1
}

missing_tools_for() {
  local tools="$1"
  local missing=""
  local t
  for t in $tools; do
    if ! tool_available "$t"; then
      missing="$missing $t"
    fi
  done
  printf '%s' "${missing# }"
}

run_self_test() {
  local bin="${POLYORCH_BIN}"
  if [ ! -x "$bin" ]; then
    echo "test-examples-real self-test FAIL: missing polyorch binary: $bin" >&2
    return 1
  fi
  local t
  t="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-real-selftest.XXXXXX")" || return 1
  selftest_tmp="$t"
  trap 'rm -rf "${selftest_tmp:-}"' EXIT
  mkdir -p "$t/tools"
  local name
  for name in pixi ctest cargo uv pnpm dotnet; do
    printf '#!/bin/sh\nexit 0\n' > "$t/tools/$name"
    chmod 755 "$t/tools/$name"
  done
  # "cmake" is intentionally absent from the planted tool path.
  local out="$t/tutorial.out"
  local rc=0
  POLYORCH_BIN="$bin" POLYORCH_REAL_TOOL_PATH="$t/tools" bash "$0" tutorial >"$out" 2>&1 || rc=$?
  if [ "$rc" -ne 0 ]; then
    echo "test-examples-real self-test FAIL: blocked run exited $rc without --require-all" >&2
    cat "$out" >&2
    return 1
  fi
  if ! grep -q '^BLOCKED ' "$out"; then
    echo "test-examples-real self-test FAIL: missing tool was not reported BLOCKED" >&2
    cat "$out" >&2
    return 1
  fi
  if grep -q '^PASS ' "$out"; then
    echo "test-examples-real self-test FAIL: missing-tool path counted PASS" >&2
    cat "$out" >&2
    return 1
  fi
  if ! grep -q 'cmake' "$out"; then
    echo "test-examples-real self-test FAIL: blocked reason does not name missing tool" >&2
    cat "$out" >&2
    return 1
  fi
  if ! grep -q 'pass=0 ' "$out"; then
    echo "test-examples-real self-test FAIL: blocked cells were counted as passed" >&2
    cat "$out" >&2
    return 1
  fi
  if POLYORCH_BIN="$bin" POLYORCH_REAL_TOOL_PATH="$t/tools" bash "$0" tutorial --require-all >/dev/null 2>&1; then
    echo "test-examples-real self-test FAIL: --require-all accepted blocked cells" >&2
    return 1
  fi
  local bout="$t/bindings.out"
  rc=0
  POLYORCH_BIN="$bin" POLYORCH_REAL_TOOL_PATH="$t/tools" bash "$0" bindings >"$bout" 2>&1 || rc=$?
  if [ "$rc" -ne 0 ]; then
    echo "test-examples-real self-test FAIL: blocked bindings run exited $rc" >&2
    cat "$bout" >&2
    return 1
  fi
  if ! grep -q '^BLOCKED ' "$bout" || grep -q '^PASS ' "$bout" || ! grep -q 'pass=0 ' "$bout"; then
    echo "test-examples-real self-test FAIL: bindings missing-tool policy broken" >&2
    cat "$bout" >&2
    return 1
  fi
  if ! grep -q 'cmake' "$bout"; then
    echo "test-examples-real self-test FAIL: bindings blocked reason does not name missing tool" >&2
    return 1
  fi
  if POLYORCH_BIN="$bin" POLYORCH_REAL_TOOL_PATH="$t/tools" bash "$0" bindings --require-all >/dev/null 2>&1; then
    echo "test-examples-real self-test FAIL: bindings --require-all accepted blocked cells" >&2
    return 1
  fi
  if bash "$0" unknown-selector >/dev/null 2>&1; then
    echo "test-examples-real self-test FAIL: unknown selector accepted" >&2
    return 1
  fi
  echo "test-examples-real self-test: PASS (missing tool BLOCKED, never PASS; --require-all/unknown selector rejected; bindings blocked policy)"
}

selector="all"
require_all=0
self_test=0
for arg in "$@"; do
  case "$arg" in
    tutorial|dependencies|bindings|self|all) selector="$arg" ;;
    --require-all) require_all=1 ;;
    --self-test) self_test=1 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "test-examples-real: unknown selector/option: $arg" >&2; usage >&2; exit 2 ;;
  esac
done

if [ "$self_test" -eq 1 ]; then
  run_self_test
  exit $?
fi

if [ ! -x "$POLYORCH_BIN" ]; then
  echo "test-examples-real: missing polyorch binary: $POLYORCH_BIN" >&2
  exit 1
fi

tmp="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-examples-real.XXXXXX")" || exit 1
trap 'rm -rf "$tmp"' EXIT

pass=0
fail_count=0
blocked=0

emit_pass() { echo "PASS $1 command=$2"; pass=$((pass + 1)); }
emit_fail() { echo "FAIL $1 command=$2 reason=$3"; fail_count=$((fail_count + 1)); }
emit_blocked() { echo "BLOCKED $1 command=$2 reason=$3"; blocked=$((blocked + 1)); }

prepare_workspace() {
  local label="$1"
  local dest="$2"
  mkdir -p "$dest" || return 1
  case "$label" in
    tutorial) cp -a "$ROOT/examples/tutorial/." "$dest/" || return 1 ;;
    dependencies) cp -a "$ROOT/examples/dependencies/." "$dest/" || return 1 ;;
    self)
      local name
      for name in polyorch.toml pixi.toml pixi.lock Cargo.toml .polyorch-version; do
        if [ -f "$ROOT/$name" ]; then cp "$ROOT/$name" "$dest/$name" || return 1; fi
      done
      ;;
    *) return 1 ;;
  esac
  rm -rf "$dest/.pixi" "$dest/.polyorch" "$dest/polyorch.lock" "$dest/dist"
}

discover_cells() {
  local label="$1"
  local ws="$2"
  local cells_file="$3"
  local list_out="$tmp/$label-list.json"
  ( cd "$ws" && "$POLYORCH_BIN" list --json >"$list_out" 2>"$tmp/$label-list.err" ) || return 1
  local targets
  targets="$(python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); print("\n".join(d["data"]["targets"]))' "$list_out")" || return 1
  local target
  for target in $targets; do
    local desc_out="$tmp/$label-$target-describe.json"
    ( cd "$ws" && "$POLYORCH_BIN" describe "target:$target" --json >"$desc_out" 2>"$tmp/$label-$target-describe.err" ) || return 1
    python3 - "$desc_out" "$label" "$target" "$cells_file" <<'PY' || return 1
import json, sys
desc_path, label, target, cells_file = sys.argv[1:5]
data = json.load(open(desc_path))["data"]
with open(cells_file, "a", encoding="utf-8") as handle:
    for action in data.get("actions", []):
        if action.get("enabled"):
            handle.write(f"{label}:{target}:{action['id']}\t{target}\t{action['id']}\n")
PY
  done
}

blocked_reason_from_output() {
  local out_file="$1"
  local err_file="$2"
  local pattern='POLYORCH_TOOL_MISSING|POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED|No such file or directory|network is unreachable|Could not resolve|Failed to connect|offline|Connection refused|Connection timed out'
  local line
  line="$(grep -E -m1 "$pattern" "$out_file" "$err_file" 2>/dev/null | head -1)"
  if [ -n "$line" ]; then
    printf '%s' "${line:0:220}"
    return 0
  fi
  return 1
}

prepare_bindings_workspace() {
  local dest="$1"
  mkdir -p "$dest" || return 1
  cp -a "$ROOT/examples/bindings/." "$dest/" || return 1
  rm -rf "$dest/.pixi" "$dest/.polyorch" "$dest/dist" "$dest/node_modules" \
    "$dest/bindings/node/node_modules" "$dest/web/node_modules" \
    "$dest/bindings/python/build" "$dest/bindings/python/src"/*.egg-info
}

extract_parity() {
  local out_file="$1"
  python3 - "$out_file" <<'PY'
import re
import sys
text = open(sys.argv[1], encoding="utf-8", errors="ignore").read()
matches = re.findall(r"polyglot_core: abi=(\d+) score=(\d+)", text)
if matches:
    print("%s %s" % matches[-1])
PY
}

bindings_step() {
  local cell="$1"
  local command_label="$2"
  shift 2
  local out_file="$tmp/bindings-${cell//:/_}.out"
  local err_file="$tmp/bindings-${cell//:/_}.err"
  local rc=0
  ( cd "$bindings_ws" && "$POLYORCH_BIN" "$@" >"$out_file" 2>"$err_file" ) || rc=$?
  if [ "$rc" -eq 0 ]; then
    emit_pass "$cell" "$command_label"
    local parity
    parity="$(extract_parity "$out_file")"
    if [ -n "$parity" ]; then
      printf '%s %s\n' "$cell" "$parity" >> "$bindings_parity_file"
    fi
    return 0
  fi
  local reason
  if reason="$(blocked_reason_from_output "$out_file" "$err_file")"; then
    emit_blocked "$cell" "$command_label" "$reason"
  else
    local detail
    detail="$(tail -1 "$err_file" 2>/dev/null)"
    if [ -z "$detail" ]; then detail="$(tail -1 "$out_file" 2>/dev/null)"; fi
    emit_fail "$cell" "$command_label" "exit=$rc ${detail:0:200}"
  fi
  return 1
}

bindings_web_smoke() {
  local ws="$1"
  local out_file="$tmp/bindings-web.out"
  local err_file="$tmp/bindings-web.err"
  local addr="$ws/.polyorch/build/web_ui/linux-x64/node/server-address.json"
  rm -f "$addr"
  ( cd "$ws/web" && PORT=0 POLYGLOT_WEB_ADDRESS_FILE="$addr" node server.mjs >"$out_file" 2>"$err_file" ) &
  local pid=$!
  local ready=0
  local i
  for i in $(seq 1 100); do
    if [ -f "$addr" ]; then ready=1; break; fi
    if ! kill -0 "$pid" 2>/dev/null; then break; fi
    sleep 0.1
  done
  if [ "$ready" -ne 1 ]; then
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    local reason
    if reason="$(blocked_reason_from_output "$out_file" "$err_file")"; then
      emit_blocked "bindings:web_ui:run" "bounded node server smoke" "$reason"
    else
      emit_fail "bindings:web_ui:run" "bounded node server smoke" "server did not publish address file"
    fi
    return 1
  fi
  local check_rc=0
  python3 - "$addr" >"$tmp/bindings-web.check" 2>&1 <<'PY' || check_rc=$?
import json
import sys
import urllib.request

info = json.load(open(sys.argv[1], encoding="utf-8"))
base = "http://%s:%s" % (info["host"], info["port"])
def get(path):
    with urllib.request.urlopen(base + path, timeout=5) as response:
        return response.status, response.read().decode("utf-8")
status, health_text = get("/api/health")
assert status == 200
health = json.loads(health_text)
assert health["status"] == "ok" and health["abiVersion"] == 1, health
status, html = get("/")
assert status == 200 and 'id="score-form"' in html
status, js = get("/app.js")
assert status == 200 and "mountApp" in js
request = urllib.request.Request(
    base + "/api/score",
    data=json.dumps({"label": "polyglot", "raw": 150}).encode("utf-8"),
    headers={"Content-Type": "application/json"},
    method="POST",
)
with urllib.request.urlopen(request, timeout=5) as response:
    payload = json.loads(response.read().decode("utf-8"))
assert payload == {"score": 2966450979, "abiVersion": 1}, payload
print("ok")
PY
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  rm -f "$addr"
  if [ "$check_rc" -eq 0 ]; then
    emit_pass "bindings:web_ui:run" "bounded node server smoke"
    return 0
  fi
  local detail
  detail="$(tail -1 "$tmp/bindings-web.check" 2>/dev/null)"
  if reason="$(blocked_reason_from_output "$tmp/bindings-web.check" "$err_file")"; then
    emit_blocked "bindings:web_ui:run" "bounded node server smoke" "$reason"
  else
    emit_fail "bindings:web_ui:run" "bounded node server smoke" "${detail:0:200}"
  fi
  return 1
}

bindings_prefix_check() {
  local root="$1"
  local workspace="$2"
  local target="$3"
  local label="$4"
  local log="$tmp/bindings-prefix-${label//:/_}.log"
  if python3 - "$root" "$workspace" "$target" >"$log" 2>&1 <<'PY'
import pathlib
import shutil
import subprocess
import sys
import tarfile
import zipfile

root = pathlib.Path(sys.argv[1]) / sys.argv[3]
workspace = pathlib.Path(sys.argv[2])
target = sys.argv[3]
core_files = [
    "include/polyglot_core.h",
    "lib/libpolyglot_core.so",
    "lib/libpolyglot_core.so.1",
    "lib/pkgconfig/polyglot_core.pc",
    "lib/cmake/polyglot_bindings/polyglot_bindingsConfig.cmake",
    "lib/cmake/polyglot_bindings/polyglot_bindingsConfigVersion.cmake",
]
common_licenses = ["share/licenses/LICENSE", "share/licenses/rust-core.LICENSE"]
core_absent = [
    "include/polyglot_core.h",
    "lib/libpolyglot_core.so",
    "lib/libpolyglot_core.so.1",
    "lib/pkgconfig/polyglot_core.pc",
    "lib/cmake/polyglot_bindings",
    "metadata",
]
specs = {
    "cpp_util": {
        "files": [
            "include/cpp_util/cpp_util.hpp",
            "include/cpp_util/cpp_util_c.h",
            "lib/libcpp_util.a",
            "lib/pkgconfig/cpp_util.pc",
            "lib/cmake/cpp_util/cpp_utilConfig.cmake",
            "lib/cmake/cpp_util/cpp_utilConfigVersion.cmake",
            "share/licenses/LICENSE",
            "share/licenses/cpp-util.LICENSE",
            "sdk-manifest.json",
        ],
        "globs": [],
        "absent": core_absent + [
            "bindings",
            "metadata/members.json",
        ],
        "licenses": {
            "share/licenses/LICENSE": workspace / "LICENSE",
            "share/licenses/cpp-util.LICENSE": workspace / "cpp-util" / "LICENSE",
        },
        "sdk_manifest": True,
    },
    "c_binding": {
        "files": core_files + [
            "lib/pkgconfig/polyglot_c.pc",
            "lib/cmake/polyglot_c_binding/polyglot_c_bindingConfig.cmake",
            "lib/cmake/polyglot_c_binding/polyglot_c_bindingConfigVersion.cmake",
            "share/licenses/LICENSE",
            "share/licenses/rust-core.LICENSE",
            "share/licenses/cpp-util.LICENSE",
            "sdk-manifest.json",
        ],
        "globs": [],
        "absent": [
            "bindings", "cpp-util", "include/cpp_util", "include/polyglot_core.hpp",
            "lib/libcpp_util.a", "lib/pkgconfig/polyglot_cpp.pc", "lib/pkgconfig/cpp_util.pc",
            "metadata", "metadata/members.json",
            "lib/cmake/polyglot_bindings/polyglotBindingsConfig.cmake",
            "lib/cmake/polyglot_c_binding/polyglotCBindingConfig.cmake",
        ],
        "licenses": {
            "share/licenses/LICENSE": workspace / "LICENSE",
            "share/licenses/rust-core.LICENSE": workspace / "rust-core" / "LICENSE",
            "share/licenses/cpp-util.LICENSE": workspace / "cpp-util" / "LICENSE",
        },
        "sdk_manifest": True,
    },
    "cpp_binding": {
        "files": core_files + [
            "include/polyglot_core.hpp",
            "lib/pkgconfig/polyglot_cpp.pc",
            "lib/cmake/polyglot_cpp_binding/polyglot_cpp_bindingConfig.cmake",
            "lib/cmake/polyglot_cpp_binding/polyglot_cpp_bindingConfigVersion.cmake",
            "share/licenses/LICENSE",
            "share/licenses/rust-core.LICENSE",
            "share/licenses/cpp-util.LICENSE",
            "sdk-manifest.json",
        ],
        "globs": [],
        "absent": [
            "bindings", "cpp-util", "include/cpp_util", "lib/libcpp_util.a",
            "lib/pkgconfig/polyglot_c.pc", "lib/pkgconfig/cpp_util.pc",
            "metadata", "metadata/members.json",
            "lib/cmake/polyglot_bindings/polyglotBindingsConfig.cmake",
            "lib/cmake/polyglot_cpp_binding/polyglotCppBindingConfig.cmake",
        ],
        "licenses": {
            "share/licenses/LICENSE": workspace / "LICENSE",
            "share/licenses/rust-core.LICENSE": workspace / "rust-core" / "LICENSE",
            "share/licenses/cpp-util.LICENSE": workspace / "cpp-util" / "LICENSE",
        },
        "sdk_manifest": True,
    },
    "rust_core": {
        "files": common_licenses,
        "globs": ["bindings/rust/*.crate"],
        "absent": core_absent + ["bindings/python", "bindings/csharp", "bindings/node", "bindings/web", "cpp-util", "metadata/members.json"],
        "licenses": {
            "share/licenses/LICENSE": workspace / "LICENSE",
            "share/licenses/rust-core.LICENSE": workspace / "rust-core" / "LICENSE",
        },
        "sdk_manifest": False,
    },
    "python_binding": {
        "files": common_licenses,
        "globs": ["bindings/python/*.whl", "bindings/python/*.tar.gz"],
        "absent": core_absent + ["bindings/rust", "bindings/csharp", "bindings/node", "bindings/web", "bindings/python/.gitignore", "cpp-util", "metadata/members.json"],
        "licenses": {
            "share/licenses/LICENSE": workspace / "LICENSE",
            "share/licenses/rust-core.LICENSE": workspace / "rust-core" / "LICENSE",
        },
        "sdk_manifest": False,
    },
    "csharp_binding": {
        "files": common_licenses,
        "globs": ["bindings/csharp/*.nupkg"],
        "absent": core_absent + ["bindings/rust", "bindings/python", "bindings/node", "bindings/web", "cpp-util", "metadata/members.json"],
        "licenses": {
            "share/licenses/LICENSE": workspace / "LICENSE",
            "share/licenses/rust-core.LICENSE": workspace / "rust-core" / "LICENSE",
        },
        "sdk_manifest": False,
    },
    "node_binding": {
        "files": common_licenses + ["bindings/node/polyglot_core.node"],
        "globs": ["bindings/node/*.tgz"],
        "absent": core_absent + ["bindings/rust", "bindings/python", "bindings/csharp", "bindings/web", "cpp-util", "metadata/members.json"],
        "licenses": {
            "share/licenses/LICENSE": workspace / "LICENSE",
            "share/licenses/rust-core.LICENSE": workspace / "rust-core" / "LICENSE",
        },
        "sdk_manifest": False,
    },
    "web_ui": {
        "files": common_licenses + [
            "bindings/web/static/index.html",
            "bindings/web/static/app.css",
            "bindings/web/static/app.js",
            "bindings/web/static/package.json",
            "bindings/web/server.mjs",
        ],
        "globs": [],
        "absent": core_absent + ["bindings/rust", "bindings/python", "bindings/csharp", "bindings/node", "bindings/web/polyglot_core.node", "bindings/web/polyglot-web-ui-0.1.0.tgz", "cpp-util", "metadata/members.json"],
        "licenses": {
            "share/licenses/LICENSE": workspace / "LICENSE",
            "share/licenses/rust-core.LICENSE": workspace / "rust-core" / "LICENSE",
        },
        "sdk_manifest": False,
    },
}
assert root.is_dir(), "missing target prefix: %s" % root
spec = specs[target]
for rel in spec["files"]:
    assert (root / rel).is_file(), "%s missing %s" % (target, rel)
for pattern in spec["globs"]:
    assert list(root.glob(pattern)), "%s missing pattern %s" % (target, pattern)
for rel in spec["absent"]:
    assert not (root / rel).exists(), "%s unexpectedly contains %s" % (target, rel)
if spec["sdk_manifest"]:
    assert (root / "sdk-manifest.json").is_file(), "%s missing sdk-manifest.json" % target
else:
    assert not (root / "sdk-manifest.json").exists(), "%s unexpectedly has sdk-manifest.json" % target
for dest, source in spec["licenses"].items():
    assert (root / dest).read_bytes() == source.read_bytes(), "%s license mismatch %s" % (target, dest)
if any((root / "bindings/web").glob("*.tgz")):
    raise AssertionError("%s unexpectedly contains source web tgz" % target)
workspace_bytes = str(workspace).encode("utf-8")

def scan_bytes(label, data):
    assert workspace_bytes not in data, "workspace absolute path leaked in %s" % label

for path in root.rglob("*"):
    if not path.is_file():
        continue
    rel = path.relative_to(root).as_posix()
    data = path.read_bytes()
    assert workspace_bytes not in data, "workspace absolute path leaked in %s" % path
    if path.suffix.lower() in {".so", ".node"}:
        if shutil.which("file"):
            file_out = subprocess.check_output(["file", str(path)], text=True)
            assert "not stripped" not in file_out and "with debug_info" not in file_out, "unstripped binary %s: %s" % (path, file_out.strip())
        if shutil.which("readelf"):
            dyn = subprocess.check_output(["readelf", "-d", str(path)], text=True)
            for line in dyn.splitlines():
                if "(RPATH)" in line or "(RUNPATH)" in line:
                    assert str(workspace) not in line, "workspace path in dynamic path %s: %s" % (path, line)
                    assert "$ORIGIN" in line, "non-relocatable dynamic path %s: %s" % (path, line)
    if path.suffix.lower() in {".whl", ".nupkg"}:
        with zipfile.ZipFile(path) as archive:
            for name in archive.namelist():
                assert not name.startswith("/") and ".." not in pathlib.PurePosixPath(name).parts, "unsafe archive member %s in %s" % (name, path)
                scan_bytes("%s:%s" % (path, name), archive.read(name))
    elif path.name.endswith((".tgz", ".crate", ".tar.gz")):
        with tarfile.open(path, "r:*") as archive:
            for member in archive.getmembers():
                assert not member.name.startswith("/") and ".." not in pathlib.PurePosixPath(member.name).parts, "unsafe archive member %s in %s" % (member.name, path)
                if member.isfile():
                    fh = archive.extractfile(member)
                    if fh is not None:
                        scan_bytes("%s:%s" % (path, member.name), fh.read())
    elif path.suffix.lower() in {".cmake", ".pc", ".json", ".txt", ".cfg", ".conf", ".toml"}:
        assert b".polyorch" not in data, ".polyorch path leaked in %s" % path
for path in root.rglob("*.dll"):
    assert workspace_bytes not in path.read_bytes(), "workspace path leaked in DLL %s" % path
print("ok")
PY
  then
    emit_pass "bindings:$label" "prefix tree check ($target)"
    return 0
  fi
  emit_fail "bindings:$label" "prefix tree check ($target)" "$(tail -1 "$log" 2>/dev/null)"
  return 1
}

bindings_combo_check() {
  local root="$1"
  local combo="$2"
  local label="$3"
  local log="$tmp/bindings-combo-${label//:/_}.log"
  if python3 - "$root" "$combo" >"$log" 2>&1 <<'PY'
import pathlib
import sys

root = pathlib.Path(sys.argv[1])
combo = sys.argv[2]
all_targets = {
    "cpp_util", "c_binding", "cpp_binding", "rust_core",
    "python_binding", "csharp_binding", "node_binding", "web_ui",
}
expected = {
    "install_native": {"cpp_util", "c_binding", "cpp_binding"},
    "install_native_web": {"cpp_util", "c_binding", "cpp_binding", "node_binding", "web_ui"},
    "install_python_csharp": {"python_binding", "csharp_binding"},
    "install_all": all_targets,
}[combo]
for target in sorted(expected):
    prefix = root / target
    assert prefix.is_dir(), "%s missing expected prefix %s" % (combo, target)
for target in sorted(all_targets - expected):
    assert not (root / target).exists(), "%s unexpectedly installed %s" % (combo, target)
print("ok")
PY
  then
    emit_pass "bindings:$label" "combination prefix set check ($combo)"
    return 0
  fi
  emit_fail "bindings:$label" "combination prefix set check ($combo)" "$(tail -1 "$log" 2>/dev/null)"
  return 1
}

bindings_snapshot() {
  local root="$1"
  local out="$2"
  python3 - "$root" "$out" <<'PY'
import hashlib
import pathlib
import sys

root = pathlib.Path(sys.argv[1])
out = pathlib.Path(sys.argv[2])
rows = []
assert root.is_dir(), "snapshot root missing: %s" % root
for path in sorted(p for p in root.rglob("*") if p.is_file() or p.is_symlink()):
    rel = path.relative_to(root).as_posix()
    if path.is_symlink():
        rows.append("L %s -> %s" % (rel, path.readlink()))
    else:
        rows.append("F %s %s" % (rel, hashlib.sha256(path.read_bytes()).hexdigest()))
out.write_text("\n".join(rows) + "\n", encoding="utf-8")
PY
}

bindings_fail_step() {
  local cell="$1"
  local command_label="$2"
  local pattern="$3"
  shift 3
  local out_file="$tmp/bindings-${cell//:/_}.out"
  local err_file="$tmp/bindings-${cell//:/_}.err"
  local rc=0
  ( cd "$bindings_ws" && "$POLYORCH_BIN" "$@" >"$out_file" 2>"$err_file" ) || rc=$?
  if [ "$rc" -eq 0 ]; then
    emit_fail "$cell" "$command_label" "unexpected success (expected fail-closed)"
    return 1
  fi
  if [ -n "$pattern" ] && ! grep -qE -- "$pattern" "$out_file" "$err_file"; then
    emit_fail "$cell" "$command_label" "exit=$rc missing expected pattern: $pattern"
    return 1
  fi
  emit_pass "$cell" "$command_label"
  return 0
}

bindings_sdk_consumers_smoke() {
  local ws="$1"
  local root="$ws/dist/install/bindings"
  local work="$tmp/bindings-sdk-consumer"
  rm -rf "$work"
  mkdir -p "$work"
  cat > "$work/CMakeLists.txt" <<'EOF'
cmake_minimum_required(VERSION 3.16)
project(sdk_consumer C CXX)
find_package(cpp_util 0.1 CONFIG REQUIRED)
find_package(polyglot_c_binding 0.1 CONFIG REQUIRED)
find_package(polyglot_cpp_binding 0.1 CONFIG REQUIRED)
find_package(polyglot_bindings 0.1 CONFIG REQUIRED)
add_executable(capp main.c)
target_link_libraries(capp PRIVATE polyglot_c_binding::polyglot_c_binding)
add_executable(cppapp main.cpp)
target_link_libraries(cppapp PRIVATE polyglot_cpp_binding::polyglot_cpp_binding cpp_util::cpp_util)
EOF
  cat > "$work/main.c" <<'EOF'
#include <stdio.h>
#include "polyglot_core.h"
int main(void) {
  if (polyglot_core_abi_version() != 1 || polyglot_core_score("polyglot", 150) != 2966450979u) return 1;
  printf("c 1 2966450979\n");
  return 0;
}
EOF
  cat > "$work/main.cpp" <<'EOF'
#include <cstdio>
#include "polyglot_core.hpp"
#include "cpp_util/cpp_util.hpp"
int main() {
  if (polyglot_core_abi_version() != 1 || polyglot_core_score("polyglot", 150) != 2966450979u) return 1;
  if (cpp_util::clamp(150, 0, 100) != 100) return 1;
  printf("cpp 1 2966450979\n");
  return 0;
}
EOF
  local log="$tmp/bindings-sdk-cmake.log"
  local rc=0
  ( cd "$work" && cmake -S . -B build "-DCMAKE_PREFIX_PATH=$root/cpp_util;$root/c_binding;$root/cpp_binding" >"$log" 2>&1 && cmake --build build >>"$log" 2>&1 ) || rc=$?
  if [ "$rc" -eq 0 ]; then
    LD_LIBRARY_PATH="$root/c_binding/lib" "$work/build/capp" >"$tmp/bindings-sdk-c.out" 2>&1 || rc=$?
    LD_LIBRARY_PATH="$root/cpp_binding/lib" "$work/build/cppapp" >"$tmp/bindings-sdk-cpp.out" 2>&1 || rc=$?
  fi
  if [ "$rc" -eq 0 ] && grep -q '^c 1 2966450979$' "$tmp/bindings-sdk-c.out" 2>/dev/null && grep -q '^cpp 1 2966450979$' "$tmp/bindings-sdk-cpp.out" 2>/dev/null; then
    emit_pass "bindings:sdk:cmake-consumers" "CMake find_package/consumer smoke for C/C++/cpp_util"
  elif reason="$(blocked_reason_from_output "$log" /dev/null)"; then
    emit_blocked "bindings:sdk:cmake-consumers" "CMake find_package/consumer smoke for C/C++/cpp_util" "$reason"
  else
    emit_fail "bindings:sdk:cmake-consumers" "CMake find_package/consumer smoke for C/C++/cpp_util" "$(tail -1 "$log" 2>/dev/null)"
  fi
  rc=0
  cat > "$work/pc_main.c" <<'EOF'
#include <stdio.h>
#include "polyglot_core.h"
int main(void) { printf("pc %u %u\n", polyglot_core_abi_version(), polyglot_core_score("polyglot", 150)); return 0; }
EOF
  cat > "$work/pc_main.cpp" <<'EOF'
#include <cstdio>
#include "polyglot_core.hpp"
#include "cpp_util/cpp_util.hpp"
int main() { printf("pccpp %u %u %d\n", polyglot_core_abi_version(), polyglot_core_score("polyglot", 150), cpp_util::clamp(150, 0, 100)); return 0; }
EOF
  (
    cd "$work" &&
    PKG_CONFIG_PATH="$root/c_binding/lib/pkgconfig" gcc pc_main.c $(PKG_CONFIG_PATH="$root/c_binding/lib/pkgconfig" pkg-config --cflags --libs polyglot_c) -o pc-capp &&
    PKG_CONFIG_PATH="$root/cpp_binding/lib/pkgconfig:$root/cpp_util/lib/pkgconfig" c++ pc_main.cpp $(PKG_CONFIG_PATH="$root/cpp_binding/lib/pkgconfig:$root/cpp_util/lib/pkgconfig" pkg-config --cflags --libs polyglot_cpp cpp_util) -o pc-cppapp
  ) >"$tmp/bindings-sdk-pc-build.log" 2>&1 || rc=$?
  if [ "$rc" -eq 0 ]; then
    LD_LIBRARY_PATH="$root/c_binding/lib" "$work/pc-capp" >"$tmp/bindings-sdk-pc-c.out" 2>&1 || rc=$?
    LD_LIBRARY_PATH="$root/cpp_binding/lib" "$work/pc-cppapp" >"$tmp/bindings-sdk-pc-cpp.out" 2>&1 || rc=$?
  fi
  if [ "$rc" -eq 0 ] && grep -q '^pc 1 2966450979$' "$tmp/bindings-sdk-pc-c.out" 2>/dev/null && grep -q '^pccpp 1 2966450979 100$' "$tmp/bindings-sdk-pc-cpp.out" 2>/dev/null; then
    emit_pass "bindings:sdk:pkg-config-consumers" "pkg-config compile/link/run smoke for C/C++/cpp_util"
  elif reason="$(blocked_reason_from_output "$tmp/bindings-sdk-pc-build.log" /dev/null)"; then
    emit_blocked "bindings:sdk:pkg-config-consumers" "pkg-config compile/link/run smoke for C/C++/cpp_util" "$reason"
  else
    emit_fail "bindings:sdk:pkg-config-consumers" "pkg-config compile/link/run smoke for C/C++/cpp_util" "$(tail -1 "$tmp/bindings-sdk-pc-build.log" 2>/dev/null)"
  fi
}

bindings_web_installed_smoke() {
  local ws="$1"
  local server="$ws/dist/install/bindings/web_ui/bindings/web/server.mjs"
  local out_file="$tmp/bindings-web-installed.out"
  local err_file="$tmp/bindings-web-installed.err"
  local addr="$tmp/bindings-web-installed-address.json"
  rm -f "$addr"
  if [ ! -f "$server" ]; then
    emit_fail "bindings:web_ui:installed-smoke" "installed web_ui static/server smoke" "missing $server"
    return 1
  fi
  ( cd "$ws" && PORT=0 POLYGLOT_WEB_ADDRESS_FILE="$addr" POLYGLOT_NODE_ENTRY="$ws/bindings/node/src/index.mjs" node "$server" >"$out_file" 2>"$err_file" ) &
  local pid=$!
  local ready=0 i
  for i in $(seq 1 100); do
    if [ -f "$addr" ]; then ready=1; break; fi
    if ! kill -0 "$pid" 2>/dev/null; then break; fi
    sleep 0.1
  done
  if [ "$ready" -ne 1 ]; then
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    if reason="$(blocked_reason_from_output "$out_file" "$err_file")"; then
      emit_blocked "bindings:web_ui:installed-smoke" "installed web_ui static/server smoke" "$reason"
    else
      emit_fail "bindings:web_ui:installed-smoke" "installed web_ui static/server smoke" "$(tail -1 "$err_file" 2>/dev/null)"
    fi
    return 1
  fi
  local check_rc=0
  python3 - "$addr" >"$tmp/bindings-web-installed.check" 2>&1 <<'PY' || check_rc=$?
import json, sys, urllib.request
info = json.load(open(sys.argv[1], encoding="utf-8"))
base = "http://%s:%s" % (info["host"], info["port"])
def get(path):
    with urllib.request.urlopen(base + path, timeout=5) as r:
        return r.status, r.read().decode("utf-8")
s1, html = get("/")
assert s1 == 200 and 'id="score-form"' in html
s2, css = get("/app.css")
assert s2 == 200 and "{" in css
s3, js = get("/app.js")
assert s3 == 200 and "mountApp" in js
s4, health = get("/api/health")
assert s4 == 200 and json.loads(health)["status"] == "ok"
req = urllib.request.Request(base + "/api/score", data=json.dumps({"label": "polyglot", "raw": 150}).encode(), headers={"Content-Type": "application/json"}, method="POST")
with urllib.request.urlopen(req, timeout=5) as r:
    payload = json.loads(r.read().decode())
assert payload == {"score": 2966450979, "abiVersion": 1}, payload
print("ok")
PY
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  rm -f "$addr"
  if [ "$check_rc" -eq 0 ]; then
    emit_pass "bindings:web_ui:installed-smoke" "installed web_ui static/server smoke"
    return 0
  fi
  emit_fail "bindings:web_ui:installed-smoke" "installed web_ui static/server smoke" "$(tail -1 "$tmp/bindings-web-installed.check" 2>/dev/null)"
  return 1
}

bindings_release_smoke() {
  local ws="$1"
  local rel="$ws/dist/release/bindings/linux-x64/0.1.0"
  local log="$tmp/bindings-release-build.log"
  if ( cd "$ws" && python3 packaging/build_release.py --workspace "$ws" ) >"$log" 2>&1; then
    emit_pass "bindings:release:build" "build per-ecosystem release aggregate"
  else
    emit_fail "bindings:release:build" "build per-ecosystem release aggregate" "$(tail -1 "$log" 2>/dev/null)"
    for cell in verify python csharp node rust web; do
      emit_fail "bindings:release:$cell" "release consumer check ($cell)" "release build failed"
    done
    return 1
  fi
  if ( cd "$ws" && python3 packaging/build_release.py --verify "$rel" ) >"$tmp/bindings-release-verify.log" 2>&1; then
    emit_pass "bindings:release:verify" "verify release manifest/checksums/SBOM"
  else
    emit_fail "bindings:release:verify" "verify release manifest/checksums/SBOM" "$(tail -1 "$tmp/bindings-release-verify.log" 2>/dev/null)"
  fi
  rm -rf "$tmp/release-py"
  python3 - "$rel" "$tmp/release-py" >"$tmp/bindings-release-py-unpack.log" 2>&1 <<'PY'
import pathlib, sys, zipfile
rel, out = sys.argv[1], sys.argv[2]
wheel = next(pathlib.Path(rel, "python").glob("*.whl"))
assert "linux_x86_64" in wheel.name, wheel.name
zipfile.ZipFile(wheel).extractall(out)
PY
  if [ $? -eq 0 ] && PYTHONPATH="$tmp/release-py" python3 -c 'import polyglot_core; print("py", polyglot_core.abi_version(), polyglot_core.score("polyglot", 150))' >"$tmp/bindings-release-py.out" 2>&1 && grep -q '^py 1 2966450979$' "$tmp/bindings-release-py.out"; then
    emit_pass "bindings:release:python" "extracted Python platform wheel imports and calls bundled core"
  else
    emit_fail "bindings:release:python" "extracted Python platform wheel imports and calls bundled core" "$(tail -1 "$tmp/bindings-release-py.out" 2>/dev/null)"
  fi
  if python3 - "$rel" >"$tmp/bindings-release-cs.log" 2>&1 <<'PY'
import pathlib, sys, zipfile
rel = pathlib.Path(sys.argv[1])
nupkg = next((rel / "csharp").glob("*.nupkg"))
with zipfile.ZipFile(nupkg) as z:
    names = set(z.namelist())
assert "runtimes/linux-x64/native/libpolyglot_core.so" in names, sorted(names)
assert any(n.endswith("PolyglotCSharp.dll") for n in names), sorted(names)
assert any(n.endswith(".nuspec") for n in names), sorted(names)
print("ok")
PY
  then
    emit_pass "bindings:release:csharp" "nupkg contains managed + linux-x64 native assets"
  else
    emit_fail "bindings:release:csharp" "nupkg contains managed + linux-x64 native assets" "$(tail -1 "$tmp/bindings-release-cs.log" 2>/dev/null)"
  fi
  rm -rf "$tmp/release-node"
  mkdir -p "$tmp/release-node"
  if tar -xzf "$rel/node/polyglot-node-binding-0.1.0.tgz" -C "$tmp/release-node" >"$tmp/bindings-release-node-unpack.log" 2>&1 && node -e 'import(process.argv[1]).then(m=>console.log("node",m.default.abiVersion(),m.default.score("polyglot",150)))' "$tmp/release-node/package/src/index.mjs" >"$tmp/bindings-release-node.out" 2>&1 && grep -q '^node 1 2966450979$' "$tmp/bindings-release-node.out"; then
    emit_pass "bindings:release:node" "extracted Node package loads bundled addon/core"
  else
    emit_fail "bindings:release:node" "extracted Node package loads bundled addon/core" "$(tail -1 "$tmp/bindings-release-node.out" 2>/dev/null)"
  fi
  rm -rf "$tmp/release-rust"
  mkdir -p "$tmp/release-rust"
  if tar -xzf "$rel/rust/polyglot_core-0.1.0.crate" -C "$tmp/release-rust" >"$tmp/bindings-release-rust.log" 2>&1 && ( cd "$tmp/release-rust/polyglot_core-0.1.0" && POLYORCH_CPP_UTIL_SDK="$rel/cpp_util" cargo check --offline ) >>"$tmp/bindings-release-rust.log" 2>&1; then
    emit_pass "bindings:release:rust" "extracted Rust crate checks with released cpp_util SDK"
  else
    emit_fail "bindings:release:rust" "extracted Rust crate checks with released cpp_util SDK" "$(tail -1 "$tmp/bindings-release-rust.log" 2>/dev/null)"
  fi
  local out_file="$tmp/bindings-release-web.out" err_file="$tmp/bindings-release-web.err" addr="$tmp/bindings-release-web-addr.json"
  rm -f "$addr"
  ( cd "$rel/web" && PORT=0 POLYGLOT_WEB_ADDRESS_FILE="$addr" node server.mjs >"$out_file" 2>"$err_file" ) &
  local pid=$!
  local ready=0 i
  for i in $(seq 1 100); do
    if [ -f "$addr" ]; then ready=1; break; fi
    if ! kill -0 "$pid" 2>/dev/null; then break; fi
    sleep 0.1
  done
  local check_rc=0
  if [ "$ready" -eq 1 ]; then
    python3 - "$addr" >"$tmp/bindings-release-web.check" 2>&1 <<'PY' || check_rc=$?
import json, sys, urllib.request
info = json.load(open(sys.argv[1], encoding="utf-8"))
base = "http://%s:%s" % (info["host"], info["port"])
with urllib.request.urlopen(base + "/", timeout=5) as r:
    assert r.status == 200 and b'id="score-form"' in r.read()
with urllib.request.urlopen(base + "/api/health", timeout=5) as r:
    assert r.status == 200 and json.loads(r.read())["status"] == "ok"
req = urllib.request.Request(base + "/api/score", data=json.dumps({"label": "polyglot", "raw": 150}).encode(), headers={"Content-Type": "application/json"}, method="POST")
with urllib.request.urlopen(req, timeout=5) as r:
    assert json.loads(r.read()) == {"score": 2966450979, "abiVersion": 1}
print("ok")
PY
  else
    check_rc=1
  fi
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  rm -f "$addr"
  if [ "$ready" -eq 1 ] && [ "$check_rc" -eq 0 ]; then
    emit_pass "bindings:release:web" "release web static/server serves UI + score API"
  else
    emit_fail "bindings:release:web" "release web static/server serves UI + score API" "$(tail -1 "$tmp/bindings-release-web.check" 2>/dev/null || tail -1 "$err_file" 2>/dev/null)"
  fi
}

bindings_cleanup_smoke() {
  local ws="$1"
  local root="$ws/dist/install/bindings"
  mkdir -p "$root/bindings"
  echo "old-legacy" > "$root/bindings/old.txt"
  bindings_fail_step "bindings:cleanup:install-fails-closed" "install target:python_binding --json (legacy staging)" "legacy staging layout detected" install target:python_binding --json || true
  bindings_fail_step "bindings:cleanup:cmake-install-fails-closed" "install target:cpp_util --json (legacy staging)" "legacy staging layout detected" install target:cpp_util --json || true
  bindings_fail_step "bindings:cleanup:confirmation-required" "clean-staging-root --json (non-TTY no flag)" "POLYORCH_USAGE_STAGING_CLEAN_CONFIRMATION_REQUIRED" clean-staging-root --json || true
  if bindings_step "bindings:cleanup:dry-run" "clean-staging-root --dry-run --json" clean-staging-root --dry-run --json; then
    if python3 - "$root" >"$tmp/bindings-cleanup-dry.log" 2>&1 <<'PY'
import pathlib, sys
root = pathlib.Path(sys.argv[1])
assert (root / "bindings" / "old.txt").is_file(), "dry-run deleted legacy content"
assert (root / "python_binding").is_dir(), "dry-run removed current target prefix"
PY
    then emit_pass "bindings:cleanup:dry-run-preview" "dry-run preserves files and current prefix"; else emit_fail "bindings:cleanup:dry-run-preview" "dry-run preserves files and current prefix" "$(tail -1 "$tmp/bindings-cleanup-dry.log")"; fi
  fi
  if bindings_step "bindings:cleanup:execute" "clean-staging-root --clear-stale-dist --json" clean-staging-root --clear-stale-dist --json; then
    if python3 - "$root" >"$tmp/bindings-cleanup-exec.log" 2>&1 <<'PY'
import pathlib, sys
root = pathlib.Path(sys.argv[1])
assert not (root / "bindings").exists(), "legacy entry not removed"
for name in ("cpp_util", "c_binding", "cpp_binding", "rust_core", "python_binding", "csharp_binding", "node_binding", "web_ui"):
    assert (root / name).is_dir(), "cleanup removed current target prefix: %s" % name
PY
    then emit_pass "bindings:cleanup:legacy-only-kept-current" "cleanup removed only known legacy entries"; else emit_fail "bindings:cleanup:legacy-only-kept-current" "cleanup removed only known legacy entries" "$(tail -1 "$tmp/bindings-cleanup-exec.log")"; fi
  fi
}

run_bindings_real() {
  local required_tools="pixi cmake ctest cargo cc c++ node uv pnpm dotnet"
  local missing
  missing="$(missing_tools_for "$required_tools")"
  if [ -n "$missing" ]; then
    local cell
    for cell in \
      bindings:env:install bindings:rust_core:build bindings:rust_core:build-repeat \
      bindings:rust_core:test bindings:rust_core:run bindings:rust_core:build-locked \
      bindings:cpp_util:build bindings:cpp_util:test bindings:cpp_util:run bindings:cpp_util:pack \
      bindings:c_binding:build bindings:c_binding:test bindings:c_binding:run bindings:c_binding:pack \
      bindings:cpp_binding:build bindings:cpp_binding:test bindings:cpp_binding:run bindings:cpp_binding:pack \
      bindings:python_binding:build bindings:python_binding:test bindings:python_binding:run bindings:python_binding:pack \
      bindings:csharp_binding:build bindings:csharp_binding:test bindings:csharp_binding:run bindings:csharp_binding:pack \
      bindings:node_binding:build bindings:node_binding:test bindings:node_binding:run bindings:node_binding:pack \
      bindings:web_ui:build bindings:web_ui:test bindings:web_ui:run bindings:web_ui:pack \
      bindings:install:cpp_util bindings:install:cpp_util-repeat bindings:prefix:cpp_util \
      bindings:install:cpp_util-modified bindings:install:cpp_util-replace bindings:prefix:cpp_util-replace \
      bindings:install:c_binding bindings:install:c_binding-repeat bindings:prefix:c_binding \
      bindings:install:cpp_binding bindings:install:cpp_binding-repeat bindings:prefix:cpp_binding \
      bindings:guard:wrong-slot bindings:guard:wrong-slot-unchanged bindings:guard:outside \
      bindings:guard:outside-absent bindings:guard:traversal bindings:guard:symlink \
      bindings:guard:symlink-unchanged bindings:install:python_binding bindings:guard:missing-artifact \
      bindings:guard:missing-artifact-unchanged bindings:install:python_binding-repeat bindings:prefix:python_binding \
      bindings:install:csharp_binding bindings:install:csharp_binding-repeat bindings:prefix:csharp_binding \
      bindings:install:rust_core bindings:install:rust_core-repeat bindings:prefix:rust_core \
      bindings:install:node_binding bindings:install:node_binding-repeat bindings:prefix:node_binding \
      bindings:install:web_ui bindings:install:web_ui-repeat bindings:prefix:web_ui \
      bindings:task:install_native bindings:task:install_native-set bindings:task:install_native:cpp_util \
      bindings:task:install_native:c_binding bindings:task:install_native:cpp_binding \
      bindings:task:install_native_web bindings:task:install_native_web-set \
      bindings:task:install_native_web:cpp_util bindings:task:install_native_web:c_binding \
      bindings:task:install_native_web:cpp_binding bindings:task:install_native_web:node_binding \
      bindings:task:install_native_web:web_ui \
      bindings:task:install_python_csharp bindings:task:install_python_csharp-set \
      bindings:task:install_python_csharp:python_binding bindings:task:install_python_csharp:csharp_binding \
      bindings:task:install_all bindings:task:install_all-set bindings:task:install_all:cpp_util \
      bindings:task:install_all:c_binding bindings:task:install_all:cpp_binding \
      bindings:task:install_all:rust_core bindings:task:install_all:python_binding \
      bindings:task:install_all:csharp_binding bindings:task:install_all:node_binding \
      bindings:task:install_all:web_ui bindings:task:install_all-repeat bindings:task:install_all-repeat-set \
      bindings:task:install_all-repeat:cpp_util bindings:task:install_all-repeat:c_binding \
      bindings:task:install_all-repeat:cpp_binding bindings:task:install_all-repeat:rust_core \
      bindings:task:install_all-repeat:python_binding bindings:task:install_all-repeat:csharp_binding \
      bindings:task:install_all-repeat:node_binding bindings:task:install_all-repeat:web_ui \
      bindings:subset:env-install bindings:subset:install-python-csharp bindings:subset:install-python-csharp-set \
      bindings:subset:install-python-csharp:python_binding bindings:subset:install-python-csharp:csharp_binding \
      bindings:subset:isolation-check bindings:install:rust-locked bindings:install:rust-frozen \
      bindings:sdk:cmake-consumers bindings:sdk:pkg-config-consumers bindings:web_ui:installed-smoke \
      bindings:release:build bindings:release:verify bindings:release:python bindings:release:csharp \
      bindings:release:node bindings:release:rust bindings:release:web \
      bindings:cleanup:install-fails-closed bindings:cleanup:cmake-install-fails-closed bindings:cleanup:confirmation-required \
      bindings:cleanup:dry-run bindings:cleanup:dry-run-preview bindings:cleanup:execute \
      bindings:cleanup:legacy-only-kept-current \
      bindings:lock:stale-script bindings:lock:restored-script \
      bindings:cpp_util:clean-locked bindings:c_binding:clean-locked bindings:parity; do
      emit_blocked "$cell" "bindings real smoke" "missing tool(s): $missing"
    done
    return 0
  fi
  bindings_ws="$tmp/shared-bindings"
  bindings_parity_file="$tmp/bindings-parity.txt"
  : > "$bindings_parity_file"
  if ! prepare_bindings_workspace "$bindings_ws"; then
    emit_fail "bindings:prepare" "prepare workspace" "cannot copy fresh workspace"
    return 1
  fi
  bindings_step "bindings:env:install" "env install --json" env install --json || true
  bindings_step "bindings:rust_core:build" "build target:rust_core --json" build target:rust_core --json || true
  bindings_step "bindings:rust_core:build-repeat" "build target:rust_core --json (repeat)" build target:rust_core --json || true
  bindings_step "bindings:rust_core:test" "test target:rust_core --json" test target:rust_core --json || true
  bindings_step "bindings:rust_core:run" "run target:rust_core --json" run target:rust_core --json || true
  bindings_step "bindings:rust_core:build-locked" "build target:rust_core --locked --json" build target:rust_core --locked --json || true
  local target verb
  for target in cpp_util c_binding cpp_binding python_binding csharp_binding node_binding; do
    for verb in build test run pack; do
      bindings_step "bindings:$target:$verb" "$verb target:$target --json" "$verb" "target:$target" --json || true
    done
  done
  bindings_step "bindings:web_ui:build" "build target:web_ui --json" build target:web_ui --json || true
  bindings_step "bindings:web_ui:test" "test target:web_ui --json" test target:web_ui --json || true
  bindings_web_smoke "$bindings_ws" || true
  bindings_step "bindings:web_ui:pack" "pack target:web_ui --json" pack target:web_ui --json || true

  rm -rf "$bindings_ws/dist"

  for target in cpp_util c_binding cpp_binding; do
    bindings_step "bindings:install:$target" "install target:$target --json" install "target:$target" --json || true
    bindings_step "bindings:install:$target-repeat" "install target:$target --json (repeat)" install "target:$target" --json || true
    bindings_prefix_check "$bindings_ws/dist/install/bindings" "$bindings_ws" "$target" "prefix:$target" || true
  done
  if [ -f "$bindings_ws/dist/install/bindings/cpp_util/include/cpp_util/cpp_util.hpp" ]; then
    printf '\n// tampered\n' >> "$bindings_ws/dist/install/bindings/cpp_util/include/cpp_util/cpp_util.hpp"
    bindings_fail_step "bindings:install:cpp_util-modified" "install target:cpp_util --json (modified prefix)" "POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED" install target:cpp_util --json || true
    bindings_step "bindings:install:cpp_util-replace" "install target:cpp_util --replace --json" install target:cpp_util --replace --json || true
    bindings_prefix_check "$bindings_ws/dist/install/bindings" "$bindings_ws" cpp_util "prefix:cpp_util-replace" || true
  else
    emit_fail "bindings:install:cpp_util-modified" "install target:cpp_util --json (modified prefix)" "cpp_util prefix missing before tamper check"
    emit_fail "bindings:install:cpp_util-replace" "install target:cpp_util --replace --json" "cpp_util prefix missing before replace check"
    emit_fail "bindings:prefix:cpp_util-replace" "prefix tree check (cpp_util replace)" "cpp_util prefix missing"
  fi

  bindings_snapshot "$bindings_ws/dist/install/bindings/cpp_util" "$tmp/cpp-util-before.txt"
  bindings_fail_step "bindings:guard:wrong-slot" "install target:python_binding --prefix cpp_util slot --json" "prefix must equal configured target slot" install target:python_binding --prefix dist/install/bindings/cpp_util --json || true
  bindings_snapshot "$bindings_ws/dist/install/bindings/cpp_util" "$tmp/cpp-util-after-wrong.txt"
  if cmp -s "$tmp/cpp-util-before.txt" "$tmp/cpp-util-after-wrong.txt"; then
    emit_pass "bindings:guard:wrong-slot-unchanged" "cpp_util managed prefix unchanged after wrong-slot failure"
  else
    emit_fail "bindings:guard:wrong-slot-unchanged" "cpp_util managed prefix unchanged after wrong-slot failure" "prefix content changed"
  fi
  bindings_fail_step "bindings:guard:outside" "install target:python_binding --prefix dist/install/outside --json" "prefix must equal configured target slot" install target:python_binding --prefix dist/install/outside --json || true
  if [ ! -e "$bindings_ws/dist/install/outside" ]; then
    emit_pass "bindings:guard:outside-absent" "outside prefix absent after fail-closed"
  else
    emit_fail "bindings:guard:outside-absent" "outside prefix absent after fail-closed" "dist/install/outside exists"
  fi
  bindings_fail_step "bindings:guard:traversal" "install target:python_binding --prefix traversal --json" "" install target:python_binding --prefix dist/install/bindings/../python_binding --json || true
  if [ ! -e "$bindings_ws/dist/install/bindings/python_binding" ]; then
    mkdir -p "$bindings_ws/dist/install/bindings"
    ln -s cpp_util "$bindings_ws/dist/install/bindings/python_binding"
    bindings_fail_step "bindings:guard:symlink" "install target:python_binding --json (symlinked prefix component)" "symlinked prefix component" install target:python_binding --json || true
    bindings_snapshot "$bindings_ws/dist/install/bindings/cpp_util" "$tmp/cpp-util-after-symlink.txt"
    if cmp -s "$tmp/cpp-util-before.txt" "$tmp/cpp-util-after-symlink.txt"; then
      emit_pass "bindings:guard:symlink-unchanged" "cpp_util prefix unchanged after symlink failure"
    else
      emit_fail "bindings:guard:symlink-unchanged" "cpp_util prefix unchanged after symlink failure" "prefix content changed"
    fi
    rm -f "$bindings_ws/dist/install/bindings/python_binding"
  else
    emit_fail "bindings:guard:symlink" "install target:python_binding --json (symlinked prefix component)" "traversal test wrote python_binding prefix"
    emit_fail "bindings:guard:symlink-unchanged" "cpp_util prefix unchanged after symlink failure" "symlink setup skipped"
  fi

  bindings_step "bindings:install:python_binding" "install target:python_binding --json" install target:python_binding --json || true
  bindings_snapshot "$bindings_ws/dist/install/bindings/python_binding" "$tmp/python-before.txt" 2>/dev/null || true
  local license="$bindings_ws/LICENSE"
  if [ -f "$license" ]; then
    mv "$license" "$tmp/LICENSE.bak"
    bindings_fail_step "bindings:guard:missing-artifact" "install target:python_binding --json (missing required source)" "No such file or directory|missing required install source" install target:python_binding --json || true
    mv "$tmp/LICENSE.bak" "$license"
    bindings_snapshot "$bindings_ws/dist/install/bindings/python_binding" "$tmp/python-after.txt" 2>/dev/null || true
    if cmp -s "$tmp/python-before.txt" "$tmp/python-after.txt"; then
      emit_pass "bindings:guard:missing-artifact-unchanged" "python prefix unchanged after preflight failure"
    else
      emit_fail "bindings:guard:missing-artifact-unchanged" "python prefix unchanged after preflight failure" "prefix content changed"
    fi
  else
    emit_fail "bindings:guard:missing-artifact" "install target:python_binding --json (missing required source)" "LICENSE missing before preflight test"
    emit_fail "bindings:guard:missing-artifact-unchanged" "python prefix unchanged after preflight failure" "LICENSE missing before preflight test"
  fi
  bindings_step "bindings:install:python_binding-repeat" "install target:python_binding --json (repeat)" install target:python_binding --json || true
  bindings_prefix_check "$bindings_ws/dist/install/bindings" "$bindings_ws" python_binding "prefix:python_binding" || true
  for target in csharp_binding rust_core node_binding web_ui; do
    bindings_step "bindings:install:$target" "install target:$target --json" install "target:$target" --json || true
    bindings_step "bindings:install:$target-repeat" "install target:$target --json (repeat)" install "target:$target" --json || true
    bindings_prefix_check "$bindings_ws/dist/install/bindings" "$bindings_ws" "$target" "prefix:$target" || true
  done

  rm -rf "$bindings_ws/dist"
  if bindings_step "bindings:task:install_native" "run task:install_native --json" run task:install_native --json; then
    bindings_combo_check "$bindings_ws/dist/install/bindings" install_native "task:install_native-set" || true
    for target in cpp_util c_binding cpp_binding; do
      bindings_prefix_check "$bindings_ws/dist/install/bindings" "$bindings_ws" "$target" "task:install_native:$target" || true
    done
  else
    emit_fail "bindings:task:install_native-set" "combination prefix set check (install_native)" "install_native did not succeed"
    for target in cpp_util c_binding cpp_binding; do
      emit_fail "bindings:task:install_native:$target" "prefix tree check ($target)" "install_native did not succeed"
    done
  fi
  rm -rf "$bindings_ws/dist"
  if bindings_step "bindings:task:install_native_web" "run task:install_native_web --json" run task:install_native_web --json; then
    bindings_combo_check "$bindings_ws/dist/install/bindings" install_native_web "task:install_native_web-set" || true
    for target in cpp_util c_binding cpp_binding node_binding web_ui; do
      bindings_prefix_check "$bindings_ws/dist/install/bindings" "$bindings_ws" "$target" "task:install_native_web:$target" || true
    done
  else
    emit_fail "bindings:task:install_native_web-set" "combination prefix set check (install_native_web)" "install_native_web did not succeed"
    for target in cpp_util c_binding cpp_binding node_binding web_ui; do
      emit_fail "bindings:task:install_native_web:$target" "prefix tree check ($target)" "install_native_web did not succeed"
    done
  fi
  rm -rf "$bindings_ws/dist"
  if bindings_step "bindings:task:install_python_csharp" "run task:install_python_csharp --json" run task:install_python_csharp --json; then
    bindings_combo_check "$bindings_ws/dist/install/bindings" install_python_csharp "task:install_python_csharp-set" || true
    for target in python_binding csharp_binding; do
      bindings_prefix_check "$bindings_ws/dist/install/bindings" "$bindings_ws" "$target" "task:install_python_csharp:$target" || true
    done
  else
    emit_fail "bindings:task:install_python_csharp-set" "combination prefix set check (install_python_csharp)" "install_python_csharp did not succeed"
    for target in python_binding csharp_binding; do
      emit_fail "bindings:task:install_python_csharp:$target" "prefix tree check ($target)" "install_python_csharp did not succeed"
    done
  fi
  rm -rf "$bindings_ws/dist"
  if bindings_step "bindings:task:install_all" "run task:install_all --json" run task:install_all --json; then
    bindings_combo_check "$bindings_ws/dist/install/bindings" install_all "task:install_all-set" || true
    for target in cpp_util c_binding cpp_binding rust_core python_binding csharp_binding node_binding web_ui; do
      bindings_prefix_check "$bindings_ws/dist/install/bindings" "$bindings_ws" "$target" "task:install_all:$target" || true
    done
  else
    emit_fail "bindings:task:install_all-set" "combination prefix set check (install_all)" "install_all did not succeed"
    for target in cpp_util c_binding cpp_binding rust_core python_binding csharp_binding node_binding web_ui; do
      emit_fail "bindings:task:install_all:$target" "prefix tree check ($target)" "install_all did not succeed"
    done
  fi
  if bindings_step "bindings:task:install_all-repeat" "run task:install_all --json (repeat)" run task:install_all --json; then
    bindings_combo_check "$bindings_ws/dist/install/bindings" install_all "task:install_all-repeat-set" || true
    for target in cpp_util c_binding cpp_binding rust_core python_binding csharp_binding node_binding web_ui; do
      bindings_prefix_check "$bindings_ws/dist/install/bindings" "$bindings_ws" "$target" "task:install_all-repeat:$target" || true
    done
  else
    emit_fail "bindings:task:install_all-repeat-set" "combination prefix set check (install_all repeat)" "repeat install_all did not succeed"
    for target in cpp_util c_binding cpp_binding rust_core python_binding csharp_binding node_binding web_ui; do
      emit_fail "bindings:task:install_all-repeat:$target" "prefix tree check ($target)" "repeat install_all did not succeed"
    done
  fi

  local main_ws="$bindings_ws"
  bindings_ws="$tmp/subset-bindings"
  if prepare_bindings_workspace "$bindings_ws"; then
    bindings_step "bindings:subset:env-install" "env install --json (subset)" env install --json || true
    if bindings_step "bindings:subset:install-python-csharp" "run task:install_python_csharp --json (subset)" run task:install_python_csharp --json; then
      bindings_combo_check "$bindings_ws/dist/install/bindings" install_python_csharp "subset:install-python-csharp-set" || true
      bindings_prefix_check "$bindings_ws/dist/install/bindings" "$bindings_ws" python_binding "subset:install-python-csharp:python_binding" || true
      bindings_prefix_check "$bindings_ws/dist/install/bindings" "$bindings_ws" csharp_binding "subset:install-python-csharp:csharp_binding" || true
      if python3 - "$bindings_ws" >"$tmp/bindings-subset-isolation.log" 2>&1 <<'PY'
import pathlib
import sys

ws = pathlib.Path(sys.argv[1])
for rel in ["cpp_util", "rust_core", "python_binding", "csharp_binding"]:
    assert (ws / ".polyorch/build" / rel).is_dir(), "expected build dir missing: %s" % rel
for rel in ["c_binding", "cpp_binding", "node_binding", "web_ui"]:
    assert not (ws / ".polyorch/build" / rel).exists(), "unrelated target build dir present: %s" % rel
print("ok")
PY
      then
        emit_pass "bindings:subset:isolation-check" "task subset build isolation check"
      else
        emit_fail "bindings:subset:isolation-check" "task subset build isolation check" "$(tail -1 "$tmp/bindings-subset-isolation.log" 2>/dev/null)"
      fi
    else
      emit_fail "bindings:subset:install-python-csharp-set" "combination prefix set check (subset)" "subset install_python_csharp did not succeed"
      emit_fail "bindings:subset:install-python-csharp:python_binding" "prefix tree check (python_binding)" "subset install_python_csharp did not succeed"
      emit_fail "bindings:subset:install-python-csharp:csharp_binding" "prefix tree check (csharp_binding)" "subset install_python_csharp did not succeed"
      emit_fail "bindings:subset:isolation-check" "task subset build isolation check" "subset install_python_csharp did not succeed"
    fi
  else
    emit_fail "bindings:subset:prepare" "prepare subset workspace" "cannot copy subset workspace"
  fi
  bindings_ws="$main_ws"
  bindings_sdk_consumers_smoke "$bindings_ws"
  bindings_web_installed_smoke "$bindings_ws" || true
  bindings_release_smoke "$bindings_ws" || true
  bindings_cleanup_smoke "$bindings_ws" || true
  bindings_step "bindings:install:rust-locked" "install target:rust_core --locked --json" install target:rust_core --locked --json || true
  bindings_step "bindings:install:rust-frozen" "install target:rust_core --frozen --json" install target:rust_core --frozen --json || true
  local script_file="$bindings_ws/packaging/install_member.js"
  if [ -f "$script_file" ]; then
    cp "$script_file" "$tmp/install_member.js.bak"
    printf '\n// stale script digest proof\n' >> "$script_file"
    bindings_fail_step "bindings:lock:stale-script" "clean target:cpp_util --locked --json (stale script digest)" "POLYORCH_LOCK_INPUT_DIGEST_MISMATCH" clean target:cpp_util --locked --json || true
    cp "$tmp/install_member.js.bak" "$script_file"
    bindings_step "bindings:lock:restored-script" "clean target:cpp_util --locked --json (restored script)" clean target:cpp_util --locked --json || true
  else
    emit_fail "bindings:lock:stale-script" "clean target:cpp_util --locked --json (stale script digest)" "install_member.js missing"
    emit_fail "bindings:lock:restored-script" "clean target:cpp_util --locked --json (restored script)" "install_member.js missing"
  fi
  bindings_step "bindings:cpp_util:clean-locked" "clean target:cpp_util --locked --json" clean target:cpp_util --locked --json || true
  bindings_step "bindings:c_binding:clean-locked" "clean target:c_binding --locked --json" clean target:c_binding --locked --json || true
  if python3 - "$bindings_parity_file" >"$tmp/bindings-parity.check" 2>&1 <<'PY'
import sys
lines = [line.strip() for line in open(sys.argv[1], encoding="utf-8") if line.strip()]
assert len(lines) >= 6, "expected parity lines from at least 6 outputs, got %r" % (lines,)
values = {line.split()[-2] + " " + line.split()[-1] for line in lines}
assert values == {"1 2966450979"}, "parity mismatch: %r" % (lines,)
print("ok")
PY
  then
    emit_pass "bindings:parity" "cross-language score parity"
  else
    emit_fail "bindings:parity" "cross-language score parity" "$(tail -1 "$tmp/bindings-parity.check" 2>/dev/null)"
  fi
  rm -rf "$bindings_ws"
}

case "$selector" in
  tutorial|dependencies|bindings|self) labels="$selector" ;;
  all) labels="tutorial dependencies bindings self" ;;
  *) usage >&2; exit 2 ;;
esac

for label in $labels; do
  if [ "$label" = "bindings" ]; then
    run_bindings_real
    continue
  fi
  case "$label" in
    tutorial) required_tools="pixi cmake ctest cargo uv pnpm dotnet" ;;
    dependencies) required_tools="pixi cmake ctest vcpkg conan" ;;
    self) required_tools="cargo pixi" ;;
  esac
  discover_ws="$tmp/discover-$label"
  if ! prepare_workspace "$label" "$discover_ws"; then
    emit_fail "$label:discovery" "prepare workspace" "cannot copy fresh workspace"
    continue
  fi
  cells_file="$tmp/cells-$label.tsv"
  : > "$cells_file"
  if ! discover_cells "$label" "$discover_ws" "$cells_file"; then
    emit_fail "$label:discovery" "polyorch list/describe --json" "cannot discover example cells"
    continue
  fi
  if [ ! -s "$cells_file" ]; then
    emit_fail "$label:discovery" "polyorch describe" "no enabled example cells discovered"
    continue
  fi
  missing="$(missing_tools_for "$required_tools")"
  if [ -n "$missing" ]; then
    while IFS=$'\t' read -r cell target verb; do
      [ -n "$cell" ] || continue
      emit_blocked "$cell" "$verb target:$target --json" "missing tool(s): $missing"
    done < "$cells_file"
    continue
  fi
  managed_block=""
  if [ "$label" = "dependencies" ]; then
    if ! "$POLYORCH_BIN" tool verify vcpkg@2026-11-30 --json >/dev/null 2>"$tmp/$label-tool-verify.err"; then
      managed_block="managed vcpkg@2026-11-30 not installed (polyorch tool verify failed)"
    fi
  fi
  if [ "$label" = "self" ]; then
    if [ ! -d "$discover_ws/.pixi/envs/default" ]; then
      managed_block="root legacy .pixi/envs/default state not prewarmed in fresh temp copy (D96 legacy provider handling required)"
    fi
  fi
  if [ -n "$managed_block" ]; then
    while IFS=$'\t' read -r cell target verb; do
      [ -n "$cell" ] || continue
      emit_blocked "$cell" "$verb target:$target --json" "$managed_block"
    done < "$cells_file"
    continue
  fi
  while IFS=$'\t' read -r cell target verb; do
    [ -n "$cell" ] || continue
    cell_ws="$tmp/cell-$label-$target-$verb"
    if ! prepare_workspace "$label" "$cell_ws"; then
      emit_fail "$cell" "$verb target:$target --json" "cannot copy fresh workspace"
      continue
    fi
    out_file="$tmp/cell.out"
    err_file="$tmp/cell.err"
    rc=0
    ( cd "$cell_ws" && "$POLYORCH_BIN" "$verb" "target:$target" --json >"$out_file" 2>"$err_file" ) || rc=$?
    if [ "$rc" -eq 0 ]; then
      emit_pass "$cell" "$verb target:$target --json"
    else
      if reason="$(blocked_reason_from_output "$out_file" "$err_file")"; then
        emit_blocked "$cell" "$verb target:$target --json" "$reason"
      else
        detail="$(tail -1 "$err_file" 2>/dev/null)"
        if [ -z "$detail" ]; then detail="$(tail -1 "$out_file" 2>/dev/null)"; fi
        emit_fail "$cell" "$verb target:$target --json" "exit=$rc ${detail:0:200}"
      fi
    fi
    rm -rf "$cell_ws"
  done < "$cells_file"
  rm -rf "$discover_ws"
done

echo "test-examples-real: summary pass=$pass fail=$fail_count blocked=$blocked"
if [ "$fail_count" -gt 0 ]; then
  exit 1
fi
if [ "$require_all" -eq 1 ] && [ "$blocked" -gt 0 ]; then
  exit 1
fi
exit 0
