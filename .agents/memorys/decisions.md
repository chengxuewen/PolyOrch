# PolyOrch Decisions

> Active append ledger. Historical entries (D1-D51) are preserved verbatim in
> `.agents/memorys/decisions/D0001-D0051.md`; see the generated index at
> `.agents/memorys/decisions/INDEX.md`. Append new `## D<n>:` entries below.

## D52: agent-governance port executed (P1 foundation + P2/P3 governance core, 2026-12-18, plan-driven)

Adopted the OpenDIADS-style `.agents/` single source and modular generator (`scripts/agents/`),
generated hubs/`CONSTRAINTS.md`/`SKILL.md`/`.mcp.json`/opencode `mcp{}`, canonical MCP registry
with codegraph + playwright + serena and a `.agents/pixi.toml` governance env, the tri-state gate
registry (`scripts/check.sh` + `scripts/lib/gate-protocol.sh` + `run-gate.sh`) with generic gates
(i18n, skills, MCP lock, numbering, context budget, memory digest, docs links, promises, scripts
lint, generated-tracked, manifest, commit-shape, selftests), memory split (status digest <8 KB,
history archive, backlog, decision chunks D1-D51 + INDEX), 45 adapted skills with single-owner
TRIGGERS, 6 roles + 3 teams, hooks + CI mirror, and C7-C9 conventions. OpenCode aligned with
OpenDIADS fields while retaining the working singular `plugin` key; provider restriction uses
`policies`; removed `oh-my-openagent` and `superpowers` plugins. Evidence: `bash scripts/check.sh`
green 15/15; `python3 scripts/agents/test_agents.py` green 14/14; `bash scripts/check.sh --strict`
green; product test baseline recorded before port (pass=84 fail=15 skip=50, environment-class).


## D53: user-directed front door polyorch.sh (2026-12-18)

The user directed a front door matching the OpenDIADS static-first pattern, overriding the port
plan's initial rejection of the `entry` gate. Added `polyorch.sh` with static commands `-h`,
`version` (CMakeLists.txt project version), `init` (hooks install + agents sync), `agents`/`mcp`
(delegating to the existing CLIs), `check`/`ci` (`scripts/check.sh`), `gate` (`scripts/gate.sh`),
and forwarded task execution via `POLYORCH_TOOLCHAIN=auto|pixi|native` into `.agents/pixi.toml`
(no task table). Added adapted `scripts/check-entry.sh` and the `entry` required gate leg. Fixed
`.agents/pixi.toml` task paths (`../scripts/...`) because pixi runs tasks with the manifest
directory (`.agents/`) as cwd; this also repaired the serena task. Evidence:
`bash scripts/check.sh --strict` green 20/20 required; `python3 scripts/agents/test_agents.py`
green 15/15.
