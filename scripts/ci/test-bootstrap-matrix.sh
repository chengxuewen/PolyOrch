#!/usr/bin/env bash
# test-bootstrap-matrix.sh -- clean-environment package-manager matrix for bootstrap.sh (D65/T1B-4).
# Runs the real bootstrap in an env -i minimal PATH with one fake distro package manager per case,
# verifying exact package command, root vs sudo selection, and compiler re-probe.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
T="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-bootstrap-matrix.XXXXXX")"
trap 'rm -rf "$T"' EXIT
FAILS=0
CHECKS=0
ok() { CHECKS=$((CHECKS+1)); }
bad() { CHECKS=$((CHECKS+1)); FAILS=$((FAILS+1)); echo "FAIL: $*"; }
assert_has() { if grep -qF -- "$2" "$1" 2>/dev/null; then ok; else bad "$3: missing '$2'"; fi; }

CORE="$T/core"; mkdir -p "$CORE"
for cmd in bash env dirname pwd uname mktemp rm sed head tr sha256sum cat chmod mkdir printf ln cp touch; do
  p="$(command -v "$cmd" 2>/dev/null || true)"; [ -n "$p" ] && ln -sf "$p" "$CORE/$cmd"
done
cat > "$T/fakecc" <<'EOF'
#!/usr/bin/env bash
out=""; compile=0; prev=""
for a in "$@"; do
  [ "$a" = "-c" ] && compile=1
  if [ "$prev" = "-o" ]; then out="$a"; fi
  prev="$a"
done
if [ "$compile" = 1 ]; then : > "$out"; else printf '#!/bin/sh\nexit 0\n' > "$out"; chmod +x "$out"; fi
exit 0
EOF
chmod +x "$T/fakecc"
cat > "$T/rustup" <<'EOF'
#!/usr/bin/env bash
if [ "${1:-}" = "run" ]; then echo "rustc 1.100.1"; exit 0; fi
exit 0
EOF
cat > "$T/cargo" <<'EOF'
#!/usr/bin/env bash
mkdir -p target/debug
printf '#!/bin/sh\nexit 0\n' > target/debug/polyorch
chmod +x target/debug/polyorch
exit 0
EOF
cat > "$T/sudo" <<'EOF'
#!/usr/bin/env bash
echo "sudo $*" >> "$FAKE_LOG"
"$@"
EOF
cat > "$T/id" <<'EOF'
#!/usr/bin/env bash
if [ "${1:-}" = "-u" ]; then echo "${FAKE_UID:-1000}"; else exec /usr/bin/id "$@"; fi
EOF
chmod +x "$T/rustup" "$T/cargo" "$T/sudo" "$T/id"

# manager|expected command
CASES=(
  "apt-get|apt-get install -y build-essential"
  "dnf|dnf install -y gcc"
  "yum|yum install -y gcc"
  "pacman|pacman -S --noconfirm gcc"
  "apk|apk add --no-cache build-base"
  "zypper|zypper install -y gcc"
)
for entry in "${CASES[@]}"; do
  manager="${entry%%|*}"; expected="${entry#*|}"
  for idkind in root sudo; do
    case_dir="$T/case-$manager-$idkind"
    mkdir -p "$case_dir/bin" "$case_dir/repo" "$case_dir/home"
    cp "$ROOT/bootstrap.sh" "$ROOT/rust-toolchain.toml" "$case_dir/repo/"
    chmod +x "$case_dir/repo/bootstrap.sh"
    cat > "$case_dir/bin/$manager" <<EOF
#!/usr/bin/env bash
echo "$manager \$*" >> "\$FAKE_LOG"
cp "$T/fakecc" "$case_dir/bin/cc"
chmod +x "$case_dir/bin/cc"
exit 0
EOF
    chmod +x "$case_dir/bin/$manager"
    log="$case_dir/log"
    if [ "$idkind" = root ]; then uid=0; else uid=1000; fi
    env -i PATH="$CORE:$T:$case_dir/bin" HOME="$case_dir/home" FAKE_LOG="$log" FAKE_UID="$uid" \
      "$case_dir/repo/bootstrap.sh" --install-compiler </dev/null >"$case_dir/out" 2>&1
    rc=$?
    if [ "$rc" -ne 0 ]; then bad "$manager/$idkind bootstrap failed (rc $rc): $(tail -2 "$case_dir/out")"; continue; fi
    assert_has "$log" "$expected" "$manager/$idkind exact command"
    if [ "$idkind" = sudo ]; then
      assert_has "$log" "sudo $expected" "$manager/$idkind sudo prefix"
    else
      if grep -qF "sudo " "$log"; then bad "$manager/root used sudo"; else ok; fi
    fi
    [ -x "$case_dir/repo/target/debug/polyorch" ] && ok || bad "$manager/$idkind build missing"
  done
done
echo "test-bootstrap-matrix: $CHECKS check(s), $FAILS failure(s)"
[ "$FAILS" -eq 0 ]
