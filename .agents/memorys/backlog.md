# PolyOrch — Agent-System Backlog

> On-demand. Agent-governance track only; product items live in status/decisions.

## Done

- [x] Agent-governance port plan recorded at `docs/plans/agent-governance-port/PLAN.md` (2026-12-18).
- [x] Plan adjudications walked one by one (8 plan items + 3 review follow-ups, 2026-12-18).

## Pending

- [x] Execute P1-P3 governance core (D52, 2026-12-18); P4 host provisioning/optional items remain.
- [ ] Deferred with triggers: full `status.json`/`status-render`/traceability stack; `observability-and-instrumentation`; optional donor skills (`archify`, `ast-grep-rewrites`, `branch-isolation-and-closeout`, `performance-optimization`, `test-harness`); CMake rule pack; `oh-my-openagent.jsonc` model alias routing.
- [ ] **Skill behavior evals** (repo-audit P2, addyosmani/agent-skills `evals/` pattern): trigger when
  a skill mis-triggers twice or the skill count grows materially; source
  `https://github.com/addyosmani/agent-skills`; add runner under `scripts/agents/` + optional leg.
- [ ] **OpenCode completion-gate plugin** (repo-audit P2, `opencode-dev-framework` pattern): trigger
  when agents claim completion without running gates; review MIT licence/security before any install.
- [ ] **Deterministic anti-slop gate** (repo-audit P2, `slop-gate`: aislop + slop-guard): trigger
  when prose/code noise recurs in review; pin external tools and check licences/CI cost first.
- [ ] **MCP offensive security review skill** (repo-audit P2, `mcp-security-review`): trigger before
  adding any MCP server beyond the current three; verify licence and run security gate + English adapt.
- [ ] **Memory size/staleness report** (repo-audit 3D): trigger when `pitfalls.md`,
  `history-archive.md`, or a decision chunk exceeds ~100 KB; report-only (append-only rule), landing
  `scripts/context-budget-check.py`, reuse `context-budget` leg.
- [ ] **CodeGraph pin upgrade** (1.6.2 -> 1.6.7 available): trigger at next host tooling refresh;
  update `scripts/agents/mcp-servers.json` + lockfile and rerun `./polyorch.sh mcp setup`/`mcp-probe`.
