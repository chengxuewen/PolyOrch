#!/usr/bin/env bash
# bootstrap.sh -- contributor bootstrap for PolyOrch v1 Linux x64 (D65, LR8).
#
# Side effects: probes/installs a C compiler only with consent, installs a pinned
# rustup-init + rust-toolchain.toml toolchain, and runs `cargo build --locked`.
# Never writes shell rc files, never writes global/repo Cargo config files, never
# upgrades the system, and never downloads a private compiler (Zig/Pixi/Nix).
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
cd "$ROOT" || exit 1

RUSTUP_INIT_VERSION="1.29.4"
RUSTUP_INIT_SHA256="dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13"
RUSTUP_INIT_OFFICIAL_URL="https://static.rust-lang.org/rustup/archive/${RUSTUP_INIT_VERSION}/x86_64-unknown-linux-gnu/rustup-init"
RUSTUP_INIT_MIRROR_URL="https://mirrors.tuna.tsinghua.edu.cn/rustup/rustup/archive/${RUSTUP_INIT_VERSION}/x86_64-unknown-linux-gnu/rustup-init"
MIRROR_CN_DIST_SERVER="https://mirrors.tuna.tsinghua.edu.cn/rustup"
MIRROR_CN_UPDATE_ROOT="https://mirrors.tuna.tsinghua.edu.cn/rustup/rustup"
MIRROR_CN_CARGO_REGISTRY="sparse+https://rsproxy.cn/index/"

usage() {
  cat <<'EOF'
usage: ./bootstrap.sh [-h|--help] [--mirror cn] [--release]
                      [--install-compiler|--no-install-compiler]

Contributor setup for PolyOrch v1 Linux x64. It:
  1. probes a C compiler with a compile+link test (honoring CC, then cc/gcc/clang;
     an existing CC or virtual-env compiler is reused without package installs);
  2. when no compiler exists, shows the exact distro package-manager command and
     (interactively, default Y) installs only the missing compiler package;
  3. installs pinned rustup-init 1.29.4 after SHA-256 verification and installs the
     toolchain declared in rust-toolchain.toml;
  4. runs `cargo build --locked` (debug by default; `--release` for release), then
     prints the binary path and next steps.

options:
  -h, --help              print this help without network, tool checks, or writes
  --mirror cn             invocation-scoped China mirror (TUNA rustup + RsProxy sparse
                          crates via a temporary Cargo config; no persistent config)
  --release               build the release profile
  --install-compiler      allow unattended distro compiler package install
  --no-install-compiler   forbid any system package writes (print hint and exit 1)

side effects / environment:
  - distro package install only (apt/dnf/yum/pacman/apk/zypper) for the missing compiler;
    no system upgrade, no shell rc/PATH/global Cargo-config writes, no compiler overwrite;
  - honors CC (exports the probed compiler as CC); writes to \$HOME/.cargo, \$HOME/.rustup,
    registry caches, the Cargo target directory, a private temp dir; optional system compiler
    package install only with consent;
  - rustup-init pin: version 1.29.4, SHA-256 dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13;
  - released-binary users need neither bootstrap nor Rust/C compiler.

exit codes: 0 success, 1 prerequisite/build failure, 2 usage error.
EOF
}

usage_err() {
  echo "bootstrap: $*" >&2
  echo "bootstrap: run ./bootstrap.sh --help for usage" >&2
  exit 2
}

fail() {
  echo "bootstrap: ERROR: $*" >&2
  exit 1
}

mirror=""
release=0
install_compiler=0
no_install_compiler=0

while [ $# -gt 0 ]; do
  case "$1" in
    -h|--help) usage; exit 0 ;;
    --mirror)
      [ $# -ge 2 ] || usage_err "--mirror requires a value (cn)"
      [ "$2" = "cn" ] || usage_err "unsupported mirror '$2' (only cn)"
      mirror="cn"
      shift 2
      ;;
    --mirror=cn) mirror="cn"; shift ;;
    --release) release=1; shift ;;
    --install-compiler) install_compiler=1; shift ;;
    --no-install-compiler) no_install_compiler=1; shift ;;
    -*) usage_err "unknown option '$1'" ;;
    *) usage_err "unknown argument '$1'" ;;
  esac
done

if [ "$install_compiler" = "1" ] && [ "$no_install_compiler" = "1" ]; then
  usage_err "--install-compiler and --no-install-compiler are mutually exclusive"
fi

[ "$(uname -s 2>/dev/null || true)" = "Linux" ] || fail "unsupported OS; bootstrap supports Linux x64 only"
[ "$(uname -m 2>/dev/null || true)" = "x86_64" ] || fail "unsupported architecture; bootstrap supports Linux x64 only"

# ---- compiler probe (compile/header, link, execute are distinct) -----------
PROBE_DETAIL=""
probe_compiler() {
  local spec="$1" tmp
  local -a cmd
  read -r -a cmd <<< "$spec"
  [ "${#cmd[@]}" -gt 0 ] || { PROBE_DETAIL="empty compiler command"; return 2; }
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-probe.XXXXXX")" || { PROBE_DETAIL="cannot create probe temp dir"; return 2; }
  cat > "$tmp/probe.c" <<'CEOF'
#include <stdio.h>
int main(void) { puts("polyorch-probe"); return 0; }
CEOF
  if ! "${cmd[@]}" -c "$tmp/probe.c" -o "$tmp/probe.o" >/dev/null 2>"$tmp/compile.err"; then
    PROBE_DETAIL="compile/header probe failed: $(head -n 1 "$tmp/compile.err" 2>/dev/null)"
    rm -rf "$tmp"
    return 2
  fi
  if ! "${cmd[@]}" "$tmp/probe.o" -o "$tmp/probe" >/dev/null 2>"$tmp/link.err"; then
    PROBE_DETAIL="link probe failed: $(head -n 1 "$tmp/link.err" 2>/dev/null)"
    rm -rf "$tmp"
    return 3
  fi
  if ! "$tmp/probe" >/dev/null 2>&1; then
    PROBE_DETAIL="probe execution failed"
    rm -rf "$tmp"
    return 4
  fi
  rm -rf "$tmp"
  return 0
}

run_compiler_check() {
  local spec="$1" rc
  probe_compiler "$spec"
  rc=$?
  case "$rc" in
    0) return 0 ;;
    2) fail "C compiler $spec is broken (header/compile probe failed: ${PROBE_DETAIL#compile/header probe failed: }); existing compiler was not overwritten" ;;
    3) fail "C compiler $spec is broken (link probe failed: ${PROBE_DETAIL#link probe failed: }); existing compiler was not overwritten" ;;
    *) fail "C compiler $spec is broken (${PROBE_DETAIL}); existing compiler was not overwritten" ;;
  esac
}

install_compiler_package() {
  local -a base
  local pkg_desc
  if command -v apt-get >/dev/null 2>&1; then
    base=(apt-get install -y build-essential); pkg_desc="Debian/Ubuntu: build-essential"
  elif command -v dnf >/dev/null 2>&1; then
    base=(dnf install -y gcc); pkg_desc="Fedora/RHEL: gcc"
  elif command -v yum >/dev/null 2>&1; then
    base=(yum install -y gcc); pkg_desc="RHEL: gcc"
  elif command -v pacman >/dev/null 2>&1; then
    base=(pacman -S --noconfirm gcc); pkg_desc="Arch: gcc"
  elif command -v apk >/dev/null 2>&1; then
    base=(apk add --no-cache build-base); pkg_desc="Alpine: build-base"
  elif command -v zypper >/dev/null 2>&1; then
    base=(zypper install -y gcc); pkg_desc="SUSE: gcc"
  else
    fail "no C compiler found and no supported distro package manager detected; install a C compiler and rerun"
  fi
  local -a cmd
  if [ "$(id -u)" -eq 0 ]; then
    cmd=("${base[@]}")
  else
    command -v sudo >/dev/null 2>&1 || fail "no C compiler found; root or sudo is required to install ($pkg_desc)"
    cmd=(sudo "${base[@]}")
  fi
  local cmd_str="${cmd[*]}"
  COMPILER_INSTALL_HINT="$cmd_str"
  if [ "$no_install_compiler" = "1" ]; then
    echo "bootstrap: no C compiler found; --no-install-compiler forbids system writes." >&2
    echo "bootstrap: install it with: $cmd_str" >&2
    exit 1
  fi
  if [ "$install_compiler" != "1" ]; then
    if [ -t 0 ]; then
      local answer=""
      read -r -p "No C compiler found. Install with: $cmd_str ? [Y/n] " answer || answer=""
      case "$answer" in
        ""|y|Y|yes|YES) ;;
        *) echo "bootstrap: compiler install declined; install it with: $cmd_str" >&2; exit 1 ;;
      esac
    else
      echo "bootstrap: no C compiler found (non-interactive); no system changes made." >&2
      echo "bootstrap: rerun interactively, with --install-compiler, or install it with: $cmd_str" >&2
      exit 1
    fi
  fi
  echo "bootstrap: installing missing C compiler package ($pkg_desc)"
  "${cmd[@]}" || fail "compiler package install failed: $cmd_str"
  local c found=""
  for c in cc gcc clang; do
    if command -v "$c" >/dev/null 2>&1; then found="$c"; break; fi
  done
  [ -n "$found" ] || fail "compiler install completed but no cc/gcc/clang was found on PATH"
  run_compiler_check "$found"
  COMPILER="$found"
}

COMPILER=""
if [ -n "${CC:-}" ]; then
  read -r -a cc_cmd <<< "${CC}"
  if ! command -v "${cc_cmd[0]}" >/dev/null 2>&1 && [ ! -x "${cc_cmd[0]}" ]; then
    fail "explicit CC='$CC' not found or not executable"
  fi
  run_compiler_check "$CC"
  COMPILER="$CC"
else
  found=""
  for c in cc gcc clang; do
    if command -v "$c" >/dev/null 2>&1; then found="$c"; break; fi
  done
  if [ -n "$found" ]; then
    run_compiler_check "$found"
    COMPILER="$found"
  else
    install_compiler_package
  fi
fi
if [ -z "${CC:-}" ]; then
  export CC="$COMPILER"
fi
echo "bootstrap: C compiler ok: $COMPILER"

# ---- mirror-scoped rustup env helper ---------------------------------------
rustup_mirror_env() {
  if [ "$mirror" = "cn" ]; then
    env RUSTUP_DIST_SERVER="$MIRROR_CN_DIST_SERVER" \
        RUSTUP_UPDATE_ROOT="$MIRROR_CN_UPDATE_ROOT" "$@"
  else
    "$@"
  fi
}

# ---- rustup-init / rustup ---------------------------------------------------
RUSTUP_BIN="$(command -v rustup 2>/dev/null || true)"
if [ -z "$RUSTUP_BIN" ] && [ -x "$HOME/.cargo/bin/rustup" ]; then
  RUSTUP_BIN="$HOME/.cargo/bin/rustup"
fi
if [ -z "$RUSTUP_BIN" ]; then
  command -v curl >/dev/null 2>&1 || fail "curl is required to download pinned rustup-init"
  command -v sha256sum >/dev/null 2>&1 || fail "sha256sum is required to verify pinned rustup-init"
  tmp_rustup="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-rustup.XXXXXX")" || fail "cannot create temp dir"
  url="$RUSTUP_INIT_OFFICIAL_URL"
  [ "$mirror" = "cn" ] && url="$RUSTUP_INIT_MIRROR_URL"
  echo "bootstrap: downloading pinned rustup-init $RUSTUP_INIT_VERSION from $url"
  if ! curl -fsSL -o "$tmp_rustup/rustup-init" "$url"; then
    rm -rf "$tmp_rustup"
    fail "failed to download pinned rustup-init from $url"
  fi
  if ! printf '%s  %s\n' "$RUSTUP_INIT_SHA256" "$tmp_rustup/rustup-init" | sha256sum -c - >/dev/null 2>&1; then
    rm -rf "$tmp_rustup"
    fail "rustup-init SHA-256 verification failed; refusing to execute unverified bytes"
  fi
  chmod +x "$tmp_rustup/rustup-init" || { rm -rf "$tmp_rustup"; fail "cannot mark rustup-init executable"; }
  if ! rustup_mirror_env "$tmp_rustup/rustup-init" -y --no-modify-path --profile minimal --default-toolchain none; then
    rm -rf "$tmp_rustup"
    fail "rustup-init failed"
  fi
  rm -rf "$tmp_rustup"
  RUSTUP_BIN="$(command -v rustup 2>/dev/null || true)"
  if [ -z "$RUSTUP_BIN" ] && [ -x "$HOME/.cargo/bin/rustup" ]; then
    RUSTUP_BIN="$HOME/.cargo/bin/rustup"
  fi
  [ -n "$RUSTUP_BIN" ] || fail "rustup-init succeeded but rustup was not found (expected under \$HOME/.cargo/bin); add it to PATH"
fi

channel="$(sed -n 's/^channel[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$ROOT/rust-toolchain.toml" 2>/dev/null | head -1)"
[ -n "$channel" ] || fail "rust-toolchain.toml is missing a pinned channel"
if rustup_mirror_env "$RUSTUP_BIN" run "$channel" rustc --version >/dev/null 2>&1; then
  echo "bootstrap: toolchain $channel already installed"
else
  echo "bootstrap: installing pinned toolchain $channel (minimal + rustfmt + clippy)"
  rustup_mirror_env "$RUSTUP_BIN" toolchain install "$channel" --profile minimal \
    --component rustfmt --component clippy || fail "rustup toolchain install $channel failed"
  rustup_mirror_env "$RUSTUP_BIN" run "$channel" rustc --version >/dev/null 2>&1 \
    || fail "toolchain $channel is not runnable after install"
fi

export PATH="$HOME/.cargo/bin:$PATH"
CARGO_BIN="$(command -v cargo 2>/dev/null || true)"
[ -n "$CARGO_BIN" ] || fail "cargo not found after toolchain install (add \$HOME/.cargo/bin to PATH and rerun)"

# ---- cargo build (mirror config is invocation-scoped only) ------------------
profile_dir="debug"
build_args=(build --locked)
if [ "$release" = "1" ]; then
  profile_dir="release"
  build_args+=(--release)
fi
if [ "$mirror" = "cn" ]; then
  tmp_cfg="$(mktemp "${TMPDIR:-/tmp}/polyorch-cargo-config.XXXXXX")" || fail "cannot create temp Cargo config"
  cat > "$tmp_cfg" <<EOF
[source.crates-io]
replace-with = "rsproxy-sparse"

[source.rsproxy-sparse]
registry = "$MIRROR_CN_CARGO_REGISTRY"
EOF
  "$CARGO_BIN" --config "$tmp_cfg" "${build_args[@]}"
  build_rc=$?
  rm -f "$tmp_cfg"
else
  "$CARGO_BIN" "${build_args[@]}"
  build_rc=$?
fi
[ "$build_rc" -eq 0 ] || fail "cargo ${build_args[*]} failed (exit $build_rc)"

bin_path="$ROOT/target/$profile_dir/polyorch"
echo "bootstrap: built $bin_path"
echo "bootstrap: next steps:"
echo "  export PATH=\"\$HOME/.cargo/bin:\$PATH\""
echo "  $bin_path --help"
echo "  bash scripts/ci/run-lane.sh fast"
exit 0
