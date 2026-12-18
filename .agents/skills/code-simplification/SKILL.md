---
name: code-simplification
description: "Reduce complexity in CMake, shell, Python and Rust/TS helper code. Apply Chesterton's Fence analysis, dead-code removal, and small focused rewrites. Use after ponytail-audit, before PRs, or when diagnosing complexity smells."
---

# Code Simplification

## Rules

- **Chesterton's Fence:** understand why a construct exists before removing it; check callers,
  tests and docs first.
- **Remove dead code and unused options** only after a repo-wide grep proves no caller uses them.
- **Prefer the native platform/standard-library form** over new helpers or abstractions.
- **Keep behavior identical:** run the narrowest relevant test before and after the simplification.
- **Small focused diffs:** split unrelated cleanups; do not mix a refactor with a behavior change.
- **Avoid deep nesting and duplicated validation:** use early returns and the repo's existing
  helpers (for example `scripts/agents/agent_common.py` for generator work).
- **CMake:** keep function names and cache-variable names stable; preserve `polyorch_*` surface
  contracts and test pins.
