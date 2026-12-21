#!/usr/bin/env bash
# test-bootstrap.sh -- fake-tool matrix for bootstrap.sh (D65/T0A-3).
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
T="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-bootstrap-test.XXXXXX")"
trap 'rm -rf "$T"' EXIT
FAILS=0
CHECKS=0

ok() { CHECKS=$((CHECKS+1)); }
bad() { CHECKS=$((CHECKS+1)); FAILS=$((FAILS+1)); echo "FAIL: $*"; }
assert_rc() { if [ "$1" = "$2" ]; then ok; else bad "$3: expected rc $2 got $1"; fi; }
assert_has() { if grep -qF -- "$2" "$1" 2>/dev/null; then ok; else bad "$3: missing '$2' in $1"; fi; }
assert_lacks() { if grep -qF -- "$2" "$1" 2>/dev/null; then bad "$3: unexpected '$2' in $1"; else ok; fi; }
assert_file() { if [ -e "$1" ]; then ok; else bad "$2: missing $1"; fi; }
assert_not_file() { if [ -e "$1" ]; then bad "$2: unexpected $1"; else ok; fi; }

CORE="$T/core"; mkdir -p "$CORE" "$T/tools" "$T/emptycc" "$T/withcc"
for cmd in bash env dirname pwd uname mktemp rm sed head tr id sha256sum cat chmod mkdir printf ln cp touch; do
  p="$(command -v "$cmd" 2>/dev/null || true)"
  [ -n "$p" ] && ln -sf "$p" "$CORE/$cmd"
done
ln -sf "$(command -v script)" "$CORE/script"

cat > "$T/fakecc" <<'EOF'
#!/usr/bin/env bash
if [ -n "${FAKE_CC_LOG:-}" ]; then echo "cc $*" >> "$FAKE_CC_LOG"; fi
out=""; compile=0; prev=""
for a in "$@"; do
  [ "$a" = "-c" ] && compile=1
  if [ "$prev" = "-o" ]; then out="$a"; fi
  prev="$a"
done
case "${FAKE_CC_MODE:-ok}" in
  compile_fail) echo "fatal error: stdio.h: No such file or directory" >&2; exit 1 ;;
  link_fail)
    if [ "$compile" = 1 ]; then : > "$out"; exit 0; fi
    echo "undefined reference to puts" >&2; exit 1 ;;
  run_fail)
    if [ "$compile" = 1 ]; then : > "$out"; exit 0; fi
    printf '#!/bin/sh\nexit 7\n' > "$out"; chmod +x "$out"; exit 0 ;;
  ok)
    if [ "$compile" = 1 ]; then : > "$out"; else printf '#!/bin/sh\nexit 0\n' > "$out"; chmod +x "$out"; fi
    exit 0 ;;
esac
EOF
chmod +x "$T/fakecc"
cp "$T/fakecc" "$T/withcc/cc"
chmod +x "$T/withcc/cc"

cat > "$T/tools/rustup" <<'EOF'
#!/usr/bin/env bash
echo "rustup $* | dist=${RUSTUP_DIST_SERVER:-} update=${RUSTUP_UPDATE_ROOT:-}" >> "$FAKE_LOG"
if [ "${1:-}" = "run" ]; then
  if [ -f "$FAKE_RUSTUP_STATE/toolchain" ]; then echo "rustc $2"; exit 0; fi
  exit 1
fi
if [ "${1:-}" = "toolchain" ] && [ "${2:-}" = "install" ]; then
  mkdir -p "$FAKE_RUSTUP_STATE"; : > "$FAKE_RUSTUP_STATE/toolchain"; exit 0
fi
exit 0
EOF
cat > "$T/tools/cargo" <<'EOF'
#!/usr/bin/env bash
echo "cargo $* | CC=${CC:-}" >> "$FAKE_LOG"
if [ "${1:-}" = "--config" ]; then
  echo "cargo-config=$2" >> "$FAKE_LOG"
  cat "$2" >> "$FAKE_LOG"
  shift 2
fi
profile=debug
for a in "$@"; do [ "$a" = "--release" ] && profile=release; done
mkdir -p "target/$profile"
printf '#!/bin/sh\necho polyorch\n' > "target/$profile/polyorch"
chmod +x "target/$profile/polyorch"
exit 0
EOF
cat > "$T/tools/sudo" <<'EOF'
#!/usr/bin/env bash
echo "sudo $*" >> "$FAKE_LOG"
"$@"
EOF
cat > "$T/tools/apt-get" <<'EOF'
#!/usr/bin/env bash
echo "apt-get $*" >> "$FAKE_LOG"
if [ -n "${FAKE_CC_DEST:-}" ] && [ -n "${FAKE_CC_SRC:-}" ]; then
  cp "$FAKE_CC_SRC" "$FAKE_CC_DEST"
  chmod +x "$FAKE_CC_DEST"
fi
exit 0
EOF
cat > "$T/tools/curl" <<'EOF'
#!/usr/bin/env bash
echo "curl $*" >> "$FAKE_LOG"
out=""
prev=""
for a in "$@"; do
  if [ "$prev" = "-o" ]; then out="$a"; fi
  prev="$a"
done
if [ -n "$out" ]; then echo "tampered-download" > "$out"; fi
exit 0
EOF
chmod +x "$T/tools/"*

# isolated curl-only tool dir (no rustup/cargo)
mkdir -p "$T/curltools"
cp "$T/tools/curl" "$T/curltools/curl"
chmod +x "$T/curltools/curl"

fresh_repo() {
  local name="$1"
  local dir="$T/repo_$name"
  mkdir -p "$dir/scripts/ci"
  cp "$ROOT/bootstrap.sh" "$dir/bootstrap.sh"
  cp "$ROOT/rust-toolchain.toml" "$dir/rust-toolchain.toml"
  chmod +x "$dir/bootstrap.sh"
  echo "$dir"
}

# pins consistency
python3 - "$ROOT" <<'PY' && ok || bad "bootstrap constants drift from pins.json/rust-toolchain.toml"
import json, pathlib, re, sys
root = pathlib.Path(sys.argv[1])
pins = json.loads((root / "scripts/ci/pins.json").read_text())
bs = (root / "bootstrap.sh").read_text()
rt = (root / "rust-toolchain.toml").read_text()
assert f'RUSTUP_INIT_VERSION="{pins["rustup_init"]["version"]}"' in bs
assert f'RUSTUP_INIT_SHA256="{pins["rustup_init"]["sha256"]}"' in bs
m = re.search(r'^channel\s*=\s*"([^"]+)"', rt, re.M)
assert m and m.group(1) == pins["rust_toolchain"]
mirror = pins["mirror_cn"]
assert mirror["rustup_dist_server"] == "https://mirrors.tuna.tsinghua.edu.cn/rustup"
assert mirror["cargo_sparse_registry"] == "sparse+https://rsproxy.cn/index/"
assert mirror["checked"] == "2026-12-21"
assert pins["rustup_init"]["source"].endswith("/rustup/archive/1.29.4/x86_64-unknown-linux-gnu/rustup-init")
assert "RUSTUP_INIT_OFFICIAL_URL" in bs and "/rustup/archive/${RUSTUP_INIT_VERSION}/" in bs
assert mirror["rustup_instance"].endswith("/archive/1.29.4/x86_64-unknown-linux-gnu/rustup-init")
assert "archive/${RUSTUP_INIT_VERSION}/x86_64-unknown-linux-gnu/rustup-init" in bs
PY

# 1. -h/--help side-effect-free
for flag in -h --help; do
  R="$(fresh_repo "help_$flag")"; H="$T/home_help_$flag"; mkdir -p "$H"; L="$T/log_help_$flag"
  env PATH="$CORE:$T/tools" HOME="$H" FAKE_LOG="$L" FAKE_RUSTUP_STATE="$T/st_help_$flag" \
    "$R/bootstrap.sh" "$flag" </dev/null >"$T/help_$flag.out" 2>&1
  assert_rc $? 0 "help $flag"
  assert_has "$T/help_$flag.out" "side effects" "help content $flag"
  [ ! -e "$L" ] && [ ! -d "$R/target" ] && [ -z "$(ls -A "$H")" ] && ok || bad "help $flag had side effects"
  assert_lacks "$T/help_$flag.out" "not-found-tool-check" "help output $flag"
done

# 2. unknown arg
R="$(fresh_repo bogus)"; H="$T/home_bogus"; mkdir -p "$H"
env PATH="$CORE:$T/tools" HOME="$H" FAKE_LOG="$T/log_bogus" FAKE_RUSTUP_STATE="$T/st_bogus" \
  "$R/bootstrap.sh" --bogus >"$T/bogus.out" 2>&1
assert_rc $? 2 "unknown argument"
assert_not_file "$T/log_bogus" "unknown arg no tools"

# 3. non-interactive missing compiler: no mutation, exit 1, hint
R="$(fresh_repo missing)"; H="$T/home_missing"; mkdir -p "$H"; L="$T/log_missing"
env PATH="$CORE:$T/tools:$T/emptycc" HOME="$H" FAKE_LOG="$L" FAKE_RUSTUP_STATE="$T/st_missing" \
  "$R/bootstrap.sh" </dev/null >"$T/missing.out" 2>&1
assert_rc $? 1 "missing compiler non-interactive"
assert_not_file "$L" "missing compiler made no tool calls"
assert_has "$T/missing.out" "apt-get install -y build-essential" "missing compiler hint"
assert_not_file "$R/target/debug/polyorch" "missing compiler no build"

# 4. --install-compiler unattended success + re-probe
R="$(fresh_repo install)"; H="$T/home_install"; mkdir -p "$H"; L="$T/log_install"; CCD="$T/cc_install"; mkdir -p "$CCD"
FAKE_RUSTUP_STATE="$T/st_install"
env PATH="$CORE:$T/tools:$CCD" HOME="$H" FAKE_LOG="$L" FAKE_RUSTUP_STATE="$FAKE_RUSTUP_STATE" \
  FAKE_CC_SRC="$T/fakecc" FAKE_CC_DEST="$CCD/cc" \
  "$R/bootstrap.sh" --install-compiler </dev/null >"$T/install.out" 2>&1
assert_rc $? 0 "install-compiler unattended"
assert_has "$L" "apt-get install -y build-essential" "exact package command"
assert_has "$L" "sudo apt-get install -y build-essential" "sudo prefix"
assert_has "$L" "rustup toolchain install 1.100.1" "toolchain install"
assert_has "$L" "cargo build --locked" "debug cargo build"
assert_file "$R/target/debug/polyorch" "debug binary"
assert_has "$T/install.out" "target/debug/polyorch" "binary path printed"
assert_has "$T/install.out" "next steps" "next steps printed"

# 5. --release build path
R="$(fresh_repo release)"; H="$T/home_release"; mkdir -p "$H"; L="$T/log_release"
env PATH="$CORE:$T/tools:$T/withcc" HOME="$H" FAKE_LOG="$L" FAKE_RUSTUP_STATE="$T/st_release" \
  "$R/bootstrap.sh" --release </dev/null >"$T/release.out" 2>&1
assert_rc $? 0 "release build"
assert_has "$L" "cargo build --locked --release" "release cargo args"
assert_file "$R/target/release/polyorch" "release binary"
assert_has "$T/release.out" "target/release/polyorch" "release path printed"
assert_lacks "$L" "apt-get" "release reused compiler"

# 6. interactive default-Y installs exact package then re-probes
R="$(fresh_repo interactive)"; H="$T/home_interactive"; mkdir -p "$H"; L="$T/log_interactive"; CCD="$T/cc_interactive"; mkdir -p "$CCD"
CCLOG="$T/cc_interactive.log"
printf '\n' | script -qec "env PATH='$CORE:$T/tools:$CCD' HOME='$H' FAKE_LOG='$L' FAKE_RUSTUP_STATE='$T/st_interactive' FAKE_CC_SRC='$T/fakecc' FAKE_CC_DEST='$CCD/cc' FAKE_CC_LOG='$CCLOG' '$R/bootstrap.sh'" /dev/null >"$T/interactive.out" 2>&1
assert_rc $? 0 "interactive default-Y"
assert_has "$L" "apt-get install -y build-essential" "interactive exact command"
assert_has "$L" "cargo build --locked" "interactive build"
assert_file "$R/target/debug/polyorch" "interactive binary"
assert_has "$CCLOG" "cc -c" "interactive re-probe compile after install"
assert_has "$CCLOG" "probe.o -o" "interactive re-probe link after install"

# 7. --no-install-compiler forbids writes
R="$(fresh_repo noinstall)"; H="$T/home_noinstall"; mkdir -p "$H"; L="$T/log_noinstall"
env PATH="$CORE:$T/tools:$T/emptycc" HOME="$H" FAKE_LOG="$L" FAKE_RUSTUP_STATE="$T/st_noinstall" \
  "$R/bootstrap.sh" --no-install-compiler </dev/null >"$T/noinstall.out" 2>&1
assert_rc $? 1 "no-install-compiler"
assert_not_file "$L" "no-install-compiler no tool calls"
assert_has "$T/noinstall.out" "forbids system writes" "no-install hint"

# 8. broken compiler: compile/header and link failures are distinct, no overwrite
for mode in compile_fail link_fail run_fail; do
  R="$(fresh_repo "broken_$mode")"; H="$T/home_broken_$mode"; mkdir -p "$H"; L="$T/log_broken_$mode"
  CCD="$T/cc_broken_$mode"; mkdir -p "$CCD"; cp "$T/fakecc" "$CCD/cc"; chmod +x "$CCD/cc"
  before="$(sha256sum "$CCD/cc" | awk '{print $1}')"
  FAKE_CC_MODE="$mode" env PATH="$CORE:$T/tools:$CCD" HOME="$H" FAKE_LOG="$L" FAKE_RUSTUP_STATE="$T/st_broken_$mode" \
    "$R/bootstrap.sh" </dev/null >"$T/broken_$mode.out" 2>&1
  assert_rc $? 1 "broken compiler $mode"
  assert_not_file "$L" "broken compiler $mode no apt-get"
  if [ "$mode" = "compile_fail" ]; then
    assert_has "$T/broken_$mode.out" "header/compile probe failed" "compile probe detail"
  elif [ "$mode" = "link_fail" ]; then
    assert_has "$T/broken_$mode.out" "link probe failed" "link probe detail"
  else
    assert_has "$T/broken_$mode.out" "probe execution failed" "execution probe detail"
  fi
  after="$(sha256sum "$CCD/cc" | awk '{print $1}')"
  [ "$before" = "$after" ] && ok || bad "existing compiler was overwritten ($mode)"
done

# 9. explicit CC skips install
R="$(fresh_repo ccenv)"; H="$T/home_ccenv"; mkdir -p "$H"; L="$T/log_ccenv"
env PATH="$CORE:$T/tools:$T/emptycc" HOME="$H" FAKE_LOG="$L" FAKE_RUSTUP_STATE="$T/st_ccenv" \
  CC="$T/fakecc" "$R/bootstrap.sh" </dev/null >"$T/ccenv.out" 2>&1
assert_rc $? 0 "explicit CC"
assert_lacks "$L" "apt-get" "explicit CC no install"
assert_has "$L" "cargo build --locked" "explicit CC builds"

# 10. virtual-env compiler on PATH skips install
R="$(fresh_repo venv)"; H="$T/home_venv"; mkdir -p "$H"; L="$T/log_venv"
env PATH="$CORE:$T/tools:$T/withcc" HOME="$H" FAKE_LOG="$L" FAKE_RUSTUP_STATE="$T/st_venv" \
  "$R/bootstrap.sh" </dev/null >"$T/venv.out" 2>&1
assert_rc $? 0 "virtual-env compiler"
assert_lacks "$L" "apt-get" "virtual-env no install"

# 11. rustup-init SHA-256 mismatch rejected
R="$(fresh_repo shabad)"; H="$T/home_shabad"; mkdir -p "$H"; L="$T/log_shabad"
env PATH="$CORE:$T/curltools:$T/withcc" HOME="$H" FAKE_LOG="$L" FAKE_RUSTUP_STATE="$T/st_shabad" \
  "$R/bootstrap.sh" </dev/null >"$T/shabad.out" 2>&1
assert_rc $? 1 "sha mismatch"
assert_has "$T/shabad.out" "SHA-256 verification failed" "sha mismatch message"
assert_has "$L" "curl -fsSL -o" "download attempted"
assert_has "$L" "archive/1.29.4/x86_64-unknown-linux-gnu/rustup-init" "pinned versioned rustup URL"
assert_not_file "$H/.cargo/rustup" "mismatch not installed"

# 11b. clang-only virtual env: compiler exported as CC for cargo/cc-rs
R="$(fresh_repo clangonly)"; H="$T/home_clangonly"; mkdir -p "$H"; L="$T/log_clangonly"; CLD="$T/clangonly"; mkdir -p "$CLD"
cp "$T/fakecc" "$CLD/clang"; chmod +x "$CLD/clang"
env PATH="$CORE:$T/tools:$CLD" HOME="$H" FAKE_LOG="$L" FAKE_RUSTUP_STATE="$T/st_clangonly" \
  "$R/bootstrap.sh" </dev/null >"$T/clangonly.out" 2>&1
assert_rc $? 0 "clang-only compiler"
assert_has "$L" "CC=clang" "probed clang exported as CC"
assert_lacks "$L" "apt-get" "clang-only no install"

# 12. --mirror cn invocation-scoped, no persistent config writes
R="$(fresh_repo mirror)"; H="$T/home_mirror"; mkdir -p "$H/.cargo" "$R/.cargo"; L="$T/log_mirror"
printf 'sentinel-user-config\n' > "$H/.cargo/config.toml"
printf 'sentinel-repo-config\n' > "$R/.cargo/config.toml"
env PATH="$CORE:$T/tools:$T/withcc" HOME="$H" FAKE_LOG="$L" FAKE_RUSTUP_STATE="$T/st_mirror" \
  "$R/bootstrap.sh" --mirror cn </dev/null >"$T/mirror.out" 2>&1
assert_rc $? 0 "mirror cn"
assert_has "$L" "dist=https://mirrors.tuna.tsinghua.edu.cn/rustup" "TUNA dist env"
assert_has "$L" "update=https://mirrors.tuna.tsinghua.edu.cn/rustup/rustup" "TUNA update env"
assert_has "$L" "replace-with = \"rsproxy-sparse\"" "rsproxy temp config"
assert_has "$L" "sparse+https://rsproxy.cn/index/" "rsproxy sparse endpoint"
[ "$(cat "$H/.cargo/config.toml")" = "sentinel-user-config" ] && ok || bad "user Cargo config rewritten"
[ "$(cat "$R/.cargo/config.toml")" = "sentinel-repo-config" ] && ok || bad "repo Cargo config rewritten"
[ ! -e "$H/.cargo/config" ] && [ ! -e "$H/.bashrc" ] && [ ! -e "$H/.zshrc" ] && ok || bad "mirror wrote rc/config files"

# 13. rerun idempotent (toolchain install skipped second time)
R="$(fresh_repo rerun)"; H="$T/home_rerun"; mkdir -p "$H"; L="$T/log_rerun"
env PATH="$CORE:$T/tools:$T/withcc" HOME="$H" FAKE_LOG="$L" FAKE_RUSTUP_STATE="$T/st_rerun" \
  "$R/bootstrap.sh" </dev/null >"$T/rerun1.out" 2>&1
assert_rc $? 0 "rerun first"
env PATH="$CORE:$T/tools:$T/withcc" HOME="$H" FAKE_LOG="$L" FAKE_RUSTUP_STATE="$T/st_rerun" \
  "$R/bootstrap.sh" </dev/null >"$T/rerun2.out" 2>&1
assert_rc $? 0 "rerun second"
count="$(grep -c "rustup toolchain install" "$L" || true)"
[ "$count" = "1" ] && ok || bad "rerun not idempotent: toolchain install count=$count"

# 14. no built-in/private Zig/Pixi/Nix downloader or curl|sh compiler path
if grep -Eiq '(curl|wget).*(zig|pixi|nix)|(zig|pixi|nix).*(curl|wget)|command -v (zig|pixi|nix)' "$ROOT/bootstrap.sh"; then
  bad "bootstrap has a Zig/Pixi/Nix downloader path"
else
  ok
fi
if grep -Eiq '(curl|wget)[^\n]*(cc|gcc|clang|build-essential)|\| *(ba)?sh([[:space:]]|$)' "$ROOT/bootstrap.sh"; then
  bad "bootstrap has a curl|sh or compiler download path"
else
  ok
fi
echo "test-bootstrap: $CHECKS check(s), $FAILS failure(s)"
[ "$FAILS" -eq 0 ]
