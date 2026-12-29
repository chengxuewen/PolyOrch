# Error Model

> Part of the [module reference](./00-overview.md). Target error/diagnostic policy for the
> next-generation implementation (D56-D65); Phase 0a draft registry/schema are in progress
> on `next`, runtime emission follows after G0b freeze.

## Exit and Status Matrix (D64 #9/#11)

| Exit | Meaning |
|---|---|
| `0` | Success; explicit SKIP after at least one executed task remains `0` with `runFinished.status = success_with_skips` and skip diagnostics |
| `1` | Build/test/task failure, timeout (`status timed_out`), user cancel (`status cancelled`), internal panic mapped with INTERNAL diagnostic; Phase 2 `--keep-going` any failure still 1 (v1 rejects the flag) |
| `2` | Usage / config / schema / lock / frozen / tool-missing / invalid plugin / platform prerequisite validation failure (including unmet glibc/libstdc++/libc prerequisite); unknown platform id/name |
| `3` | Only when requested target/valid canonical platform is unsupported by current PolyOrch capability and **no task executed** (never silent green) |

`runFinished.exitCode` in NDJSON matches process exit code. Failure/validation takes
priority over skip. Query commands with `--json` always emit a single JSON envelope
`{schemaVersion, command, data, diagnostics}` (failures `data: null` + diagnostics +
matching exit). Execution commands with `--json` always emit NDJSON ending in
`runFinished` (pre-run validation/config/lock failures emit no task events but a terminal
`runFinished` with diagnostics/exitCode). Human mode diagnostics go to stderr.

## Diagnostics Registry and Object

- Codes are immutable ASCII strings `POLYORCH_<AREA>_<SLUG>` with fixed AREA set: CONFIG,
  LOCK, FROZEN, TOOL, PLATFORM, ADAPTER, PROVIDER, TASK, PROVENANCE, RELEASE, USAGE,
  INTERNAL.
- Single registry `schemas/diagnostics.json` is `{schemaVersion: 1, codes: [{code,
  severity, area, summary, explanation, help?, replacement?}]}` (98 initial codes); schema
  file `schemas/diagnostics.schema.json` defines the object and `$defs.registry`. Generated docs/objects and CI gate enforce every emitted code
  registered, every registered code tested/explained, no ad-hoc string codes.
- Emitted diagnostic object: `{code, severity: error|warning|note|help, message, help?,
  target?, task?, related?, detail?}`. `message` and `help` are human-editable; `code` is
  the machine contract; codes never renamed/reused; deprecated codes stay registered with
  replacement metadata. Query/event/human output reuse the same object; plugin errors map
  via fixed `error.data` with `pluginCode` preserved and registry-owned diagnostic code.
- Secrets never appear in logs/events/diagnostics/provenance; secret names may appear.
  Platform prerequisite failures report required vs found values and remediation hints;
  package-manager names are hints only.

## Failure Policy

| Failure | Policy |
|---|---|
| Optional capability absent (unimplemented provider/verb) | Explicit SKIP exit 3 only when no task executed, or explicit failure where required; never silent green |
| Toolchain provenance suspicious / wrong tool | Fail hard stable TOOL/PROVIDER diagnostic; no silent ambient fallback |
| Provider/tool substitution locked/frozen | Reject with stable diagnostic; `system` only if explicitly locked/config-selected; never silent fallback |
| Missing locked tool/environment under `--frozen` | Hard failure exit 2 before task execution; no downloads/installs/environment/lock writes; allowed task outputs/logs/provenance |
| Non-hermetic/system provider under `--frozen` | Hard failure; explicit system fallback allowed only default/`--locked`, recorded `locked: false`/non-hermetic |
| Lock drift / manifest-input mismatch under `--locked` | Hard failure exit 2; never rewrites lock |
| Config unknown key/unknown ref/cycle/unsafe path/free-form metadata | Validation failure exit 2 before execution (CONFIG diagnostics) |
| Workspace path escape / unsafe copy/link/archive | Validation/operation failure; fd-relative confinement, special/multi-link rejection, permission/cross-device diagnostics, never silent degrade; leaf fs validation exit 2, runtime I/O exit 1 |
| JS script nonzero/throw / limit exceeded / cancellation | Task failure exit 1 (or `status timed_out/cancelled`); process tree killed; capture logs/events; redaction |
| Platform prerequisite mismatch | Hard failure exit 2 before execution/import (PLATFORM diagnostic); valid unsupported capability no task executed exit 3; unknown platform exit 2 |
| Dirty tree/dev override/untracked/submodule or lock mismatch | Normal runs proceed with warning diagnostics and provenance origin `dev`; only clean exact-tagged commit + matching lock yields `release`; locked/frozen dev overrides and digest mismatches still fail hard |
| Secret missing in `secrets` or missing `pass_env` variable | Hard failure; values redacted best-effort streaming literal in textual surfaces; encoded/binary/task artifacts not guaranteed (documented; rotate on suspected leak) |
| Internal panic/crash | Exit 1 with INTERNAL diagnostic; task tree cleanup; no silent pass |
| Plugin protocol violation/crash/timeout/cancel | Fixed application error/diagnostic; cancelled request still responds once; process tree cleanup; plugin cannot emit authoritative runFinished/exit code |

Schema/contract evolution follows D64 #11: four versioned contracts (config `schema`,
lock `schemaVersion`, machine interface query/event/diagnostic `schemaVersion`,
provenance/artifact `schemaVersion`); config strict unknown keys, additive optional fields
only with raised PolyOrch requirement; machine readers ignore unknown fields/events/enum
values; breaking changes bump version + migration notes/dual-emit; `polyorch migrate`
explicit, never silent edits.

## Related Documents

- [`./01-contract.md`](./01-contract.md)
- [`./04-testing-strategy.md`](./04-testing-strategy.md)
- [`../architecture.md`](../architecture.md) §7
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §7
