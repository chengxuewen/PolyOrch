# Error Model

> Part of the [module reference](./00-overview.md). Target error/diagnostic policy for the
> next-generation implementation (D56-D62), not implemented yet.

## Exit Codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | Build/test/task execution failure (including failed gates; internal panic/crash maps here with an INTERNAL diagnostic) |
| `2` | Usage / config / schema / lock / frozen / tool-missing / platform prerequisite validation failure (before task execution) |
| `3` | Explicit capability SKIP / unsupported with no task executed (never silent green) |

`runFinished.exitCode` in NDJSON events matches the process exit code. Query commands
return diagnostics in the single JSON envelope; execution NDJSON events carry
`taskDiagnostic` and final `runFinished`.

## Diagnostics Registry

- Diagnostic codes are immutable ASCII strings `POLYORCH_<AREA>_<SLUG>` with fixed AREA
  set: CONFIG, LOCK, FROZEN, TOOL, PLATFORM, ADAPTER, PROVIDER, TASK, PROVENANCE, RELEASE,
  USAGE, INTERNAL.
- Single registry `schemas/diagnostics.json` records `{code, severity, area, summary,
  explanation, replacement?}`; docs and diagnostic objects are generated/validated from
  it. CI gate requires every emitted/registered code consistency, a test/explanation for
  every registered code, and forbids ad-hoc string codes.
- Diagnostic object: `{code, severity: error|warning|note|help, message, target?, task?,
  related?, detail?}`. Messages are human-editable; codes are the machine contract; codes
  are never renamed/reused; deprecated codes stay registered with replacement metadata.
- Secret values never appear in logs/events/diagnostics/provenance; secret names may
  appear. Platform prerequisite failures report required vs found values and remediation
  hints; package-manager package names are hints only, never parse/check keys.

## Failure Policy

| Failure | Policy |
|---|---|
| Optional capability absent (for example an unimplemented provider/verb) | Explicit SKIP (exit 3) or explicit failure only where required; never silent green |
| Toolchain provenance suspicious / wrong tool | Fail hard with stable TOOL/PROVIDER diagnostic; no silent fallback to ambient tools |
| Missing locked tool/environment under `--frozen` | Hard failure before task execution; no downloads/installs/writes |
| Non-hermetic state under `--frozen` | Hard failure; explicit `system` fallback is allowed only in default/`--locked` and recorded `hermetic: false` |
| Lock drift / manifest-input mismatch under `--locked` | Hard failure (exit 2); never rewrites lock |
| Config unknown key/unknown ref/cycle/unsafe path | Validation failure before execution (CONFIG diagnostics) |
| Workspace path escape / unsafe copy/link | Validation/operation failure; symlink/hardlink confinement enforced; permission/cross-device failures never silently degrade |
| JS script nonzero exit / limit exceeded / cancellation | Task failure (exit 1) or cancellation path; process tree killed; captured logs/events |
| Platform prerequisite mismatch | Hard failure before execution/import (PLATFORM diagnostic) for mandatory prerequisites |
| Release from dirty tree/dev override | Refused; release artifacts require clean committed config/lock |
| Secret missing in `secrets` allowlist | Hard failure; values redacted everywhere |
| Internal panic/crash | Maps to exit 1 with INTERNAL diagnostic; task tree cleanup; no silent pass |

Schema/contract evolution follows D61/R5: additive same-major changes only; breaking
changes require major/schemaVersion bump and migration notes; `polyorch migrate` explicit,
never silent edits.

## Related Documents

- [`./01-contract.md`](./01-contract.md)
- [`./04-testing-strategy.md`](./04-testing-strategy.md)
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §7
