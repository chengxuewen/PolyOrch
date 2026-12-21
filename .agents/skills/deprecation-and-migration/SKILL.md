---
name: deprecation-and-migration
description: "Deprecate and migrate safely in this repo: mark the old surface, publish a migration path, keep an alias until consumers move, then remove. Use when removing an API/flag/skill, renaming an export, or replacing a dependency surface."
type: process
notes: "deprecate and migrate without breakage"
---

# Deprecation & Migration (this workspace)

## Overview

- Deprecation is a **two-phase** move: mark + migrate first, remove later. Removing without a
  migration path breaks consumers silently.
- PolyOrch keeps one source of truth per surface: CMake helper APIs (`cmake/PolyOrch*.cmake`),
  skills under `.agents/skills/`, and decisions in `.agents/memorys/decisions.md`. The
  `security-hardening` skill is the current security surface; `review-hardcode` is not a live
  skill directory.
- For CMake options/knobs keep the existing alias until the migration window closes; for skills
  mark `status: deprecated`; for protocol/ABI-like helper contracts follow `api-interface-design`.

## When to Use

- Removing/renaming an exported CMake helper, option/knob, CLI wrapper, or skill.
- Replacing a dependency's surface (e.g. an MCP server or a helper script).
- A breaking change that needs a migration window.

## Process (steps + checkpoints + exit)

1. **List consumers**: grep the repo (and known embedding hosts) for the symbol/flag/skill name.
   For old-line CMake knobs, check `cmake/`, `tests/cases/`, and `examples/` (the old CMake
   line is maintenance-only; its historical surface inventory lives in git history).
   Checkpoint: you know who breaks.
2. **Mark the old surface**: keep a documented alias/option with a deprecation note pointing at
   the replacement; for skills use `status: deprecated` and name the replacement.
3. **Publish the migration path**: update the docs (`docs/architecture.md`, module docs,
   `AGENTS.md` if generated) and, for ABI/contract changes, the header/contract mirror
   (`api-interface-design`).
4. **Keep the alias** until consumers migrate; a removed alias is a silent break.
5. **Remove** only after the migration window, with the removal recorded in `decisions.md`
   (D-series).
6. **Verify**: old references gone (grep), new path covered by a case/test, gates green:
   `bash scripts/check.sh --strict` and the affected `cmake -P tests/cases/<case>.cmake` or
   `bash tests/run.sh`.
7. **Exit**: marked -> migrated -> removed, each step evidenced; removal has a D-entry.

## Rationalizations (anti-excuse)

| Excuse | Rebuttal |
|--------|----------|
| "just delete it, nobody uses it" | Grep first; "nobody" is an assumption. |
| "skip the alias" | Without it, a consumer fails with no pointer to the replacement. |
| "one release removes it all" | A breaking change needs a window; migrate, then remove. |
| "no need to record the removal" | The D-entry is how the next person knows why it vanished. |

## Red Flags

- Deleting a symbol/skill with live references.
- A breaking change with no migration note.
- An alias with no deprecation marker or replacement pointer.
- Removal not recorded in `decisions.md`.

## Verification (evidence)

- `grep -rn '<name>'` shows only the migration note / no references.
- The replacement path has a passing case/test or a documented runbook.
- `bash scripts/check.sh --strict` green (plus the affected CMake case or `bash tests/run.sh`).

## References

- `api-interface-design` -- contract/ABI mirror discipline.
- `documentation-and-adrs` -- record the removal decision.
- `.agents/skills/security-hardening/SKILL.md` -- the current security skill surface.
- `.agents/skills/skill-authoring/SKILL.md` -- skill lifecycle and registry rules.
