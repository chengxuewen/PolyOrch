---
name: routing
description: "Task routing map by artifact surface and blast radius. Use to choose the owning PolyOrch role or team and its gates."
mode: primary
lead: agent-infra
members: [agent-infra, build-ci, cmake-surface, release-captain]
skills: [skill-router, think-before-act]
---
# Task routing map (orchestration intent, host-neutral)

The main session is the lead. Route by artifact surface and blast radius:

| Category | Signal | Route | Gates |
|---|---|---|---|
| CMake helper API | `cmake/**`, `tests/cases/**` | `cmake-surface` + `delivery-review` | `bash tests/run.sh`, `bash scripts/gate.sh` |
| Build/CI/tests/hooks | `CMakeLists.txt`, `tests/` (non-case), `scripts/` (non-agent), `.github/` | `build-ci` | `bash scripts/check.sh --strict`, `bash tests/run.sh` |
| Governance | `.agents/**`, `scripts/agents/**`, `scripts/check.sh` | `agent-infrastructure` team | `agents-cli check`, `test_agents.py`, `check.sh --strict` |
| Release/version | version bump, sentinel, attribution | `release-captain` | gates + pin consistency |

Choose one category first; never mix delivery with governance in one batch. Any claim gets an
`evidence-critic` pass.
