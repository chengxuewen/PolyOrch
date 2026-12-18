---
name: repo-triage
description: "Layer triage for an ambiguous task in PolyOrch: map the ask to cmake helpers, tests, examples, scripts/agents, or docs, then route to the right skill and governing rules."
---

# Repo Triage

Use the layer table to locate the owning surface before editing.

| Layer | Location | Governing rules | Typical skills |
|---|---|---|---|
| CMake helper API | `cmake/*.cmake` | `.agents/rules/common`, `cpp` as relevant | `api-interface-design`, `test-driven-development` |
| Tests and fixtures | `tests/`, `scripts/ctest.sh` | `.agents/rules/common/testing.md` | `test-driven-development`, `debugging-and-error-recovery` |
| Examples | `examples/` | `.agents/rules/common`, language packs | `incremental-implementation`, `browser-testing` |
| Governance tooling | `.agents/`, `scripts/agents/`, `scripts/check.sh` | `common/tool-routing.md`, `agents.md` | `agent-infra` role, `skill-authoring` |
| Docs | `docs/`, `README*.md` | `common/communication.md`, docs conventions | `doc-audit`, `documentation-and-adrs` |
| Release/version | `CMakeLists.txt`, sentinel/tests | `C0-C8` conventions | `release-captain` role, `shipping-and-launch` |

If scope is still unclear, use `skill-router`; do not guess a layer.
