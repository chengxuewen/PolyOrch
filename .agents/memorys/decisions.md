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


## D54: governance audit repairs (2026-12-18)

A full post-port audit found donor-specific drift and gate gaps; repaired them in one pass:
adapted the remaining skill bodies and common rules to PolyOrch's real CMake/CMake-case/governance
commands and paths; fixed LSP launch (`.opencode/lsp-launch.sh` resolves node from the governance
pixi env; `init-lsp-wrap.mjs` installs npm/pip LSPs project-locally; `clang-tools`,
`rust-analyzer`, `pip`, `cmake-language-server` live in `.agents/pixi.toml`); added
`bootstrap.sh` and wired `polyorch.sh init`; CI now resolves `POLYORCH_COMMIT_RANGE` and runs
the gate under the pinned env; added `gate-ruling-evidence.sh` (D52+ evidence floor),
`check-agents-links.py`, generic `mcp_probe.py` handshakes with the optional `mcp-probe` leg;
strengthened `gate-mcp.py` (dynamic servers), `check-manifest.py`, and
`check-generated-tracked.py`; ignored `.serena/` and `.agents/.lsp-prefix/`; repaired stale
documentation paths and counts. Evidence: `bash scripts/check.sh --strict`, `scripts/check-entry.sh`,
and `python3 scripts/agents/test_agents.py` green (current counts live in status.md).


## D55: repo-audit adjudications executed (2026-12-18, user-adjudicated one by one)

After the full repo-audit, five adjudications were ruled one by one and applied together:
1. **Skills ownership (B):** retire `ecosystem-scan`; `repo-audit` owns local audit plus external
   ecosystem scan; trigger ownership consolidated in `.agents/skills/TRIGGERS.md`; `doc-audit`
   and `skill-router` references updated.
2. **OpenSpec skills (A):** remove the six `openspec-*` skills (no CLI installed; stale
   CLI-generated copies with donor paths); no OpenSpec CLI adopted.
3. **Stray tracked files + gate blind spot (B):** delete tracked `keyword` and the
   `tests/build --package .../` scratch directory; C4 scans every text file (extensionless and
   `.cmake` included) and translates one unmarked comment in `cmake/PolyOrchRustHelpers.cmake`;
   add `scripts/check-tree-hygiene.py` and the `tree-hygiene` leg (root/tests allowlists,
   whitespace-free tracked paths).
4. **Inventory drift (B):** sync `AGENTS.md` STRUCTURE/metadata/commands and remove volatile
   fields; sync `.agents/rules/README.md`; add `scripts/agents/check-inventory.py` and the
   `inventory` leg; add C10; AGENTS COMMANDS points to `.agents/memorys/conventions.md`.
5. **External P2 candidates (A):** defer skill behavior evals, OpenCode completion-gate plugin,
   deterministic anti-slop gate, and MCP offensive review skill to `.agents/memorys/backlog.md`
   with re-evaluation triggers.

Evidence: `bash scripts/check.sh --strict`, `python3 scripts/agents/test_agents.py`, and the
negative self-tests in `scripts/gate-i18n.sh`, `scripts/check-tree-hygiene.py`, and
`scripts/agents/check-inventory.py`.
