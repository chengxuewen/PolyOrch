---
name: observability-and-instrumentation
description: "Add useful diagnostics to PolyOrch helpers and scripts: clear STATUS/error messages, structured test logs, and evidence-friendly reports. Use when debugging runtime behavior or extending a diagnostic gate."
---

# Observability and Instrumentation

PolyOrch's observable surfaces are CMake `message(STATUS|WARNING|FATAL_ERROR)` output, pixi/script
logs, test-suite logs, and generated debug/IDE metadata.

## Guidelines

- Emit actionable messages: what was attempted, the effective path/configuration, the fix hint.
- Never hide a failure behind a generic success line; preserve the exit code and the evidence file.
- Prefer a small, deterministic diagnostic row or test marker over ad-hoc printing.
- Keep paths portable (relative or `${CMAKE_CURRENT_SOURCE_DIR}` based) and do not print secrets.
- When a diagnostic is gated, add a negative fixture that proves the diagnostic is observed.
