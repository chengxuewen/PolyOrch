#!/usr/bin/env bash
# Optional real-device lane (not part of check.sh --strict).
# Prints visible SKIP/BLOCKED when Android/iOS native tools are unavailable.
set -euo pipefail

if [[ "${1:-}" == "--self-test" ]]; then
  bash -n "$0"
  echo "test-device-real self-test ok"
  exit 0
fi

BLOCKED=0
if command -v adb >/dev/null 2>&1; then
  echo "adb: $(adb version 2>/dev/null | head -n 1)"
else
  echo "BLOCKED: adb not found on PATH"
  BLOCKED=1
fi
if command -v emulator >/dev/null 2>&1; then
  echo "emulator: $(emulator -version 2>/dev/null | head -n 1 || true)"
else
  echo "BLOCKED: emulator not found on PATH"
  BLOCKED=1
fi
if [[ "$(uname -s)" == "Darwin" ]] && command -v xcrun >/dev/null 2>&1; then
  echo "xcrun: $(xcrun --version 2>/dev/null | head -n 1 || true)"
else
  echo "SKIP: iOS real lane requires macOS with xcrun"
fi
if [[ "$BLOCKED" -eq 1 ]]; then
  echo "RESULT: BLOCKED (no Android tools); see docs/derived/devices.md"
  exit 0
fi
if [[ "${POLYORCH_DEVICE_REAL:-}" == "1" ]]; then
  if [[ -n "${POLYORCH_BIN:-}" && -n "${POLYORCH_MANIFEST:-}" ]]; then
    echo "opt-in read-only: device list"
    "$POLYORCH_BIN" device list --manifest "$POLYORCH_MANIFEST" --json >/dev/null
    echo "PASS device list"
    echo "opt-in read-only: doctor --devices"
    "$POLYORCH_BIN" doctor --devices --manifest "$POLYORCH_MANIFEST" --json >/dev/null
    echo "PASS doctor --devices"
  else
    echo "SKIP opt-in read-only checks: set POLYORCH_BIN and POLYORCH_MANIFEST"
  fi
else
  echo "SKIP opt-in read-only scenarios: set POLYORCH_DEVICE_REAL=1 POLYORCH_BIN=... POLYORCH_MANIFEST=..."
fi
echo "RESULT: tools available; manual write scenarios remain explicit opt-in (docs/derived/devices.md)"
