#!/usr/bin/env bash
# run-msrv.sh -- check the declared workspace MSRV toolchain and cargo check --locked.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
cd "$ROOT" || exit 2
if [ "${1:-}" = "--self-test" ]; then
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-msrv-selftest.XXXXXX")"
  printf '[workspace.package]\nrust-version = "0.0.0"\n' > "$tmp/Cargo.toml"
  if POLYORCH_MSRV_CARGO_TOML="$tmp/Cargo.toml" POLYORCH_MSRV_VERSION_ONLY=1 bash "$0" >/dev/null 2>&1; then
    echo "run-msrv self-test FAIL: bogus declared MSRV accepted"
    rm -rf "$tmp"; exit 1
  fi
  rm -rf "$tmp"
  echo "run-msrv self-test ok: undeclared/mismatched MSRV fails closed"
  exit 0
fi
CARGO_TOML="${POLYORCH_MSRV_CARGO_TOML:-$ROOT/Cargo.toml}"
msrv="$(sed -n '/^\[workspace\.package\]/,/^\[/s/^rust-version[[:space:]]*=[[:space:]]*"\([^"]*\)"/\1/p' "$CARGO_TOML" | head -1)"
if [ -z "$msrv" ]; then
  echo "run-msrv: missing [workspace.package] rust-version in $CARGO_TOML" >&2
  exit 1
fi
if ! command -v rustup >/dev/null 2>&1; then
  echo "run-msrv: rustup not available; install toolchain $msrv" >&2
  exit 1
fi
got="$(rustup run "$msrv" rustc --version 2>/dev/null || true)"
if [ -z "$got" ]; then
  echo "run-msrv: declared MSRV toolchain $msrv is not installed (fails closed)" >&2
  exit 1
fi
if [[ "$msrv" == *.*.* ]]; then
  case "$got" in
    "rustc $msrv "*) ;;
    *) echo "run-msrv: toolchain mismatch: declared $msrv, got $got" >&2; exit 1 ;;
  esac
else
  case "$got" in
    "rustc $msrv."*) ;;
    *) echo "run-msrv: toolchain mismatch: declared $msrv, got $got" >&2; exit 1 ;;
  esac
fi
if [ "${POLYORCH_MSRV_VERSION_ONLY:-0}" = "1" ]; then
  echo "run-msrv: ok ($got)"
  exit 0
fi
rustup run "$msrv" cargo check --workspace --locked
