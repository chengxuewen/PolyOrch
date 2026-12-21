# AgentsKit Governance Refactor Implementation Plan

> **Status:** Implemented 2026-12-21 (Tasks 1-5); verification: AgentsKit check 0 errors / 0 warnings, `test_agents.py` 20/20, `bash scripts/check.sh --strict` ok=25 skip=0 optional_skip=1 fail=0. Open items remain under §6.

> **For agentic workers:** REQUIRED SUB-SKILL: Use parallel-subagent-delivery (recommended for multi-task dispatch) or executing-plans (inline) to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Migrate PolyOrch's agent governance onto the pinned AgentsKit submodule while keeping PolyOrch's project-specific hubs, memory, and strong gates.

**Architecture:** AgentsKit becomes the engine for canonical `.agents/targets.json` schema 3, `.agents/mcp.json` schema 2, MCP/OpenCode generated layers, and baseline governance checks. A thin `scripts/agents/` extension keeps PolyOrch-specific `AGENTS.md`/`SKILL.md`/`CONSTRAINTS.md` generation, memory/context-budget/numbering/quotas/inventory/rule-ref gates, MCP provisioning/probing, and staged pre-commit checks.

**Tech Stack:** Python 3.8+ standard-library AgentsKit (git submodule at `tools/AgentsKit`), Python/bash PolyOrch gates, JSON/TOML/YAML frontmatter, Git hooks.

**Spec:** `docs/plans/agentskit-governance-refactor/PLAN.md` is the adjudicated design record; `docs/plans/agent-governance-port/PLAN.md` remains the historical 2026-12-18 governance-port record.

## Global Constraints

- `.agents/` is the single source of truth for rules, skills, roles, teams, memory, targets, and MCP selection; never add a second config tree.
- `.agents/mcp.local.json` remains local-only, gitignored, never rendered, and never committed.
- **Single writer per generated file:** AgentsKit owns `.mcp.json`, `.opencode/opencode.json` `mcp{}`, and `.opencode/agents/*`; PolyOrch owns `AGENTS.md` marked regions, `SKILL.md`, and `CONSTRAINTS.md`. No two tools may write the same file.
- **No generated-layer hand edits (C7):** edit sources, then run the unified sync; `check` must pass on the staged index without modifying the worktree.
- **Gate integrity (C0/C2):** every new or changed gate/test carries a planted-violation negative proof before it is trusted; never weaken or filter findings to get green.
- **English artifacts (C4):** all plan, decision, memory, comment, and commit text stays English.
- **Permissions:** keep `my` read-only role downgrade behavior; no write/exec tools on `read_only: true` roles.
- **Existing behavior preserved:** `./polyorch.sh agents` and pre-commit entrypoints remain; `./polyorch.sh mcp setup`/`mcp_probe.py` continue to provision and verify MCP tools; existing 38 skills and 84 rule files stay authoritative; no AgentsKit packs are copied in this refactor.
- **License boundary (D66):** AgentsKit is currently `UNLICENSED`; use it only as an internal submodule tool, do not copy its `packs/`/`templates/` content into PolyOrch, and record license confirmation as an open item before public redistribution or future pack copies.

## Review Focus

- A stale `.agents/agents/targets.json` or `mcpServers` reader surviving the schema 3/2 migration: it must fail loudly in tests instead of silently reading defaults.
- `agents-cli.py check --staged` on a snapshot where `tools/AgentsKit` is a gitlink-only entry: the wrapper must execute AgentsKit from the real checkout while checking the temporary staged snapshot.
- AgentsKit `sync` and PolyOrch `hubs-links.py` writing the same path or running in the wrong order: repeated sync must be byte-identical and `check` must not rewrite files.
- `.opencode/opencode.json` non-MCP keys (model, compaction, plugin, instructions, lsp, policies, commands, references) accidentally dropped by sync.
- A hidden/vendor rule directory reintroducing the 736 false `RULE_LINK_BROKEN` findings after the upstream AgentsKit fix.
- Team frontmatter or role `skills:` references becoming invalid after migration; a read-only role gaining write tools in `.opencode/agents/`.
- MCP launcher collision: never run `agents-kit init` in PolyOrch and never overwrite the existing `scripts/agents/mcp-launch.sh`.

---

## 1. Baseline and Scope

- Current branch state at planning time: HEAD `9d8cf4b`; `tools/AgentsKit` submodule commit `833fc3b`; earlier submodule/gate adaptations are staged but not yet committed and must be preserved.
- Current governance: 38 skills, 84 rule Markdown files, 6 roles, 3 teams, 26 `scripts/check.sh` legs; legacy `.agents/agents/targets.json` (schema 0) and schema 1 `.agents/mcp.json`; custom `scripts/agents/{agents-cli,hubs-links,skills-links,mcp-links,agent-lint,test_agents,mcp_cli,...}.py` and MCP launcher.
- AgentsKit v0.1.0 provides `init`, `adopt`, `packs install`, `workspace`, `sync`, `check`, `status`, `doctor`, `mcp`; root `AGENTS.md` marker rendering, `check --staged`/`--worktrees`, and `upgrade` remain placeholders.
- Existing `.agents/.pixi/` and `.agents/.lsp-prefix/` are ignored by Git; `.opencode/agents/` is currently ignored by Git but will become tracked generated output after Task 3.
- No skill/rule content is replaced or bulk-installed from AgentsKit packs; `targets.json.packs` stays empty until a separate opt-in adjudication.

## 2. Adjudication Record

Date: 2026-12-21. All items were presented one at a time in plain text and user-adjudicated one by one.

| # | Decision | Ruling | Key note |
|---|---|---|---|
| 1 | AgentsKit vs PolyOrch responsibility boundary | A | AgentsKit owns the generic engine; keep a thin PolyOrch extension for hubs, memory, and project-specific gates |
| 2 | Canonical targets/MCP configuration migration | A | Hand-migrate to `.agents/targets.json` schema 3 and `.agents/mcp.json` schema 2; remove legacy fields; `websearch` becomes a disabled custom remote entry |
| 3 | MCP launcher, provisioning, and pins | A | Keep PolyOrch's local `mcp_cli.py setup`/`mcp-launch.sh`/`mcp-serve.mjs`/`mcp_probe.py`; schema 2 uses explicit command overrides; do not run `agents-kit init` |
| 4 | Roles/teams and OpenCode agent cards | A | Keep the 6 PolyOrch roles and 3 teams; add AgentsKit team frontmatter; render and track `.opencode/agents/` via AgentsKit |
| 5 | Skills/rules packs | A | Keep current 38 skills/84 rules authoritative; no `packs install` in this refactor; selective additions need a later ruling |
| 6 | Entrypoint, hooks, and staged check | A | Keep `agents-cli.py` as a thin orchestrator (AgentsKit sync/check + PolyOrch hub/gates); retire `mcp-links.py` after parity; preserve pre-commit staged semantics |
| 7 | AgentsKit rules-gate false positives | A | Fix upstream AgentsKit to skip hidden/vendor/nested-repo directories and add tests; fix 7 `book-to-skill` placeholder links; bump submodule pin |
| 8 | License and distribution boundary | A | Treat AgentsKit as an internal submodule tool only; copy no pack/template content; record license confirmation as an open item |
| 9 | Plan location and decision write-back | A | New tracked plan + D66 record + docs hub/status/generated-layer updates |

## 3. Target File Structure and Ownership

| Path | Owner after migration | Responsibility |
|---|---|---|
| `.agents/targets.json` | AgentsKit schema 3 | Hosts, source root, packs metadata, forbidden paths |
| `.agents/mcp.json` | AgentsKit schema 2 | Canonical MCP selection with explicit PolyOrch launcher overrides; `websearch` disabled custom remote |
| `.agents/agents/*.md` | AgentsKit + PolyOrch custom roles | 6 role sources with frontmatter; rendered by AgentsKit to `.opencode/agents/*.md` |
| `.agents/teams/*.md` | AgentsKit schema + PolyOrch teams | 3 team sources with YAML frontmatter |
| `.agents/skills/`, `.agents/rules/` | PolyOrch | 38 skills, 84 rules; no bulk AgentsKit packs |
| `.opencode/opencode.json` | AgentsKit | Generated `mcp{}` plus preserved non-MCP host keys |
| `.opencode/agents/*.md` | AgentsKit | Generated role cards, tracked in Git, read-only downgrade preserved |
| `.mcp.json` | AgentsKit | Generated project MCP layer |
| `AGENTS.md` regions, `SKILL.md`, `CONSTRAINTS.md` | PolyOrch `hubs-links.py` | Project hubs generated from `.agents/` and `scripts/check.sh --list` |
| `scripts/agents/agents-cli.py` | PolyOrch thin orchestrator | Unified `sync`/`check`/`status`/`check --staged`; calls AgentsKit + thin generators |
| `scripts/agents/mcp-launch.sh`, `mcp-serve.mjs`, `mcp-servers.json`, `mcp_cli.py`, `mcp_probe.py` | PolyOrch | Keep local provisioning, offline launcher, pin registry, and handshake probe |
| `scripts/agents/mcp-links.py` | Retired | Removed after AgentsKit MCP sync/check parity is verified |
| `scripts/agents/{hubs-links,skills-links,agent-lint,test_agents,check-generated-tracked,gate-mcp}.py` | PolyOrch | Adapt to schema 3/2 and preserve project-specific checks |
| `tools/AgentsKit` | Submodule pin | Upstream fix commit + pinned pointer; never edited without upstream commit |

## 4. Tasks

### Task 1: Prerequisite — Upstream AgentsKit rules-gate fix and placeholder links

**Files:**
- Modify (upstream AgentsKit checkout before pin bump): `agents_kit/gates/rules.py`, `tests/test_governance_gates.py`
- Modify (PolyOrch): `.agents/skills/book-to-skill/SKILL.md`, `.agents/skills/book-to-skill/README.md`, `tools/AgentsKit` (submodule pointer)
- None of these edits may be made inside the submodule without committing them to the AgentsKit repository first.

**Interfaces:**
- Produces: an AgentsKit commit whose `RulesGate` skips hidden directories under `.agents/` (names starting with `.`), `node_modules`, `__pycache__`, and nested directories containing `.git`; normal rule files under `.agents/rules/` still report broken links.
- Produces: PolyOrch submodule pointer updated to that commit; `book-to-skill` no longer contains Markdown links to generated-only files (`glossary.md`, `patterns.md`, `cheatsheet.md`, `tools/discovery_tax.py`, `BACKERS.md`) in prose that AgentsKit scans\).

- [x] **Step 1:** In AgentsKit `tests/test_governance_gates.py`, add a fixture with a broken link under `.agents/.pixi/dep/README.md`, a nested git repo under `.agents/vendor/.git`, and a broken link under `.agents/rules/common/bad.md`; assert the first two are ignored and the third is `RULE_LINK_BROKEN`. Run `python3 -m unittest discover -s tests` and verify the new test fails before the implementation.
- [x] **Step 2:** Update `RulesGate.validate` traversal to prune hidden directories below `source_dir`, `node_modules`, `__pycache__`, and nested `.git` directories; keep normal `.agents/rules/**/*.md` checks intact. Re-run the AgentsKit unit suite and verify the new test is green.
- [x] **Step 3:** Commit the upstream AgentsKit fix on its repository branch; update the PolyOrch submodule pointer to that commit.
- [x] **Step 4:** Replace the 7 `book-to-skill` placeholder Markdown links with inline code or fenced example text without changing skill behavior; run `rg -n '\]\((glossary|patterns|cheatsheet|tools/discovery_tax|BACKERS)' .agents/skills/book-to-skill` and expect zero hits.
- [x] **Step 5:** Run `python3 tools/AgentsKit/scripts/dev.py --repo . check --json` and verify the `.pixi`/`.lsp-prefix`/`book-to-skill` false positives are gone; remaining findings must only be the real migration items tracked by Tasks 2-3.

### Task 2: Canonical configuration migration

**Files:**
- Create: `.agents/targets.json`
- Delete: `.agents/agents/targets.json`
- Modify: `.agents/mcp.json`, `.agents/mcp.local.json.example` (schema 2 example if applicable)
- Modify: `scripts/agents/agent_common.py`, `mcp_cli.py`, `gate-mcp.py`, `test_agents.py` (schema 3/2 readers)
- Test: `scripts/agents/test_agents.py`

**Interfaces:**
- `.agents/targets.json`: `schema: 3`, `kit_version: "0.1.0"`, `source: ".agents"`, `locale: "en"`, `packs: []`, `hosts[]` with:
  - `{"label":"opencode","kind":"opencode","enabled":true,"file":".opencode/opencode.json","surfaces":["instructions","mcp","agents"],"agents_source":".agents/agents","agents_target":".opencode/agents","skills":[".agents/skills"]}`
  - `{"label":"project","kind":"mcp","enabled":true,"file":".mcp.json","surfaces":["mcp"],"mcp_launcher":"scripts/agents/mcp-launch.sh"}`
  - `forbidden_paths` keeps the existing list including `.troe/skills`.
- `.agents/mcp.json`: `schema: 2`, `launcher: "scripts/agents/mcp-launch.sh"`, `servers`:
  - `local-codegraph`, `local-playwright`, `local-serena` enabled with explicit `command: "bash"`, `args: ["scripts/agents/mcp-launch.sh", "<name>"]`
  - `local-mcap` `{"enabled": false}`
  - `websearch` custom remote `{"enabled": false, "type": "remote", "url": "https://websearch.opencode.ai"}`
- Remove obsolete target fields (`opencode_extra_mcp`, `opencode_file`, `mcp_file`, `skills_delivery`, `rules`/`skills`/`mcp` booleans, `generated_files`/regions metadata) and update thin scripts to derive their paths from the schema or fixed project constants; keep `.opencode/opencode.json` non-MCP keys unchanged on sync.

- [x] **Step 1:** Write a failing `scripts/agents/test_agents.py` assertion that loads `.agents/targets.json` expecting schema 3 hosts, `.agents/mcp.json` expecting schema 2 servers, all three local servers enabled with explicit `bash scripts/agents/mcp-launch.sh <name>` args, `local-mcap` disabled, and `websearch` disabled remote; also assert `.agents/agents/targets.json` is absent and `opencode_extra_mcp` no longer appears. Run the test and observe red.
- [x] **Step 2:** Write `.agents/targets.json` schema 3 and delete `.agents/agents/targets.json`; update `.agents/mcp.json` schema 2 and `.agents/mcp.local.json.example` shape per AgentsKit protocol; keep the pin registry `scripts/agents/mcp-servers.json` unchanged (codegraph `1.6.2` remains authoritative in this refactor).
- [x] **Step 3:** Adapt `scripts/agents/agent_common.py`, `mcp_cli.py`, `gate-mcp.py`, and any `check-generated-tracked.py` reader to schema 3/2; grep for `opencode_extra_mcp`, `mcpServers`, and `.agents/agents/targets.json` in `scripts/agents/` and remove stale reads. Re-run the test and observe green.
- [x] **Step 4:** Run a dry-run AgentsKit sync (`python3 tools/AgentsKit/scripts/dev.py --repo . sync --dry-run --diff`) and record the diff; verify `.mcp.json` and `.opencode/opencode.json` MCP entries are semantically equivalent to the pre-migration generated files (apart from AgentsKit's stable header/format) and that non-MCP opencode keys are unchanged.

### Task 3: Roles and teams migration

**Files:**
- Modify: `.agents/teams/agent-infrastructure.md`, `.agents/teams/delivery-review.md`, `.agents/teams/routing.md`
- Modify: `.gitignore`
- Create/generated: `.opencode/agents/*.md` (6 role cards)
- Modify: `scripts/agents/agent-lint.py`, `scripts/agents/test_agents.py`, `.agents/AGENTS.md`, `AGENTS.md` (structure/notes)

**Interfaces:**
- Each team file starts with YAML frontmatter: `name` (matches filename stem), `description`, `mode: primary`, `lead`, `members` (existing role names), `skills` (existing skill names), and keeps the existing prose body below `---`.
- `.opencode/agents/<role>.md` is generated by AgentsKit from `.agents/agents/<role>.md`; role names, `read_only` downgrade, and `.opencode/agents/` tracking are checked by `test_agents.py`.
- `agent-lint.py` retains the PolyOrch-specific `My acceptance:` check and team member existence; it does not fight AgentsKit frontmatter validation.

- [x] **Step 1:** Add a failing test in `scripts/agents/test_agents.py` that parses each `.agents/teams/*.md` frontmatter and asserts required keys, `name` = filename, `members` exist in `.agents/agents/`, and `skills` exist in `.agents/skills/`; assert `.opencode/agents/` is not ignored by `git check-ignore` and expected generated role cards exist after sync.
- [x] **Step 2:** Convert the 3 team files to YAML frontmatter preserving their current members and orchestration intent; run the test and observe the team assertions green and role-card assertion red before sync.
- [x] **Step 3:** Remove `/.opencode/agents/` from root `.gitignore`; run `python3 tools/AgentsKit/scripts/dev.py --repo . sync --dry-run --diff`, then `sync`; verify all 6 `.opencode/agents/*.md` are generated, read-only roles retain `permission` deny fields and lack edit/write/bash tools, and rerunning sync is byte-identical.
- [x] **Step 4:** Update `scripts/agents/agent-lint.py` to ignore `targets.json` no longer living under `.agents/agents/` and keep `My acceptance:` validation; update `.agents/AGENTS.md` and `AGENTS.md` structure/notes to list `.agents/targets.json`, `.agents/mcp.json`, `.opencode/agents/`, and the 6 roles without stale `targets.json` in `.agents/agents/`.

### Task 4: Thin script adaptation and unified entrypoint

**Files:**
- Modify: `scripts/agents/agents-cli.py`, `agent_common.py`, `hubs-links.py`, `skills-links.py`, `check-generated-tracked.py`, `test_agents.py`
- Retire: `scripts/agents/mcp-links.py` (remove after parity)
- Keep unchanged in behavior: `scripts/agents/mcp_cli.py`, `mcp-launch.sh`, `mcp-serve.mjs`, `mcp-servers.json`, `mcp_probe.py`, `scripts/hooks/pre-commit`, `./polyorch.sh agents`
- Test: `scripts/agents/test_agents.py`

**Interfaces:**
- `agents-cli.py sync` order is deterministic: (1) `python3 tools/AgentsKit/scripts/dev.py --repo <root> sync`; (2) PolyOrch `hubs-links.py sync`; (3) optional project-specific checks? `sync` returns 0 only if both succeed; no AgentsKit output path is also written by PolyOrch.
- `agents-cli.py check` runs AgentsKit `check --json` first (fails on AgentsKit error findings), then PolyOrch-specific checks (`skills-links.py`, `agent-lint.py`, `test_agents.py`, `hubs-links.py` check); `status` reports both tools without changes.
- `agents-cli.py check --staged` materializes the staged index into a temp dir exactly as today, then invokes the real checkout's `tools/AgentsKit/scripts/dev.py --repo <temp>` plus PolyOrch checks against that temp snapshot; it must not require `tools/AgentsKit` inside the temp tree and must never modify the worktree.
- `hubs-links.py` continues to generate `AGENTS.md` markers, `SKILL.md`, and `CONSTRAINTS.md`; uses new schema paths or fixed project constants and fails if required templates are missing.

- [x] **Step 1:** Extend `scripts/agents/test_agents.py` with a staged-snapshot test: create a temporary index snapshot using `git checkout-index` (or the same helper), run the wrapper check against it from the real repo, assert it uses real `tools/AgentsKit` and reports drift when a generated file is modified in the temp tree; observe red before implementation.
- [x] **Step 2:** Implement `agents-cli.py` orchestration and helper functions; adapt `hubs-links.py`, `skills-links.py`, `check-generated-tracked.py`, and `agent_common.py` to the new config paths/keys. Remove `mcp-links.py` calls from `agents-cli.py` and confirm AgentsKit MCP sync/check produces the same `.mcp.json`/opencode MCP selection (including preserved non-MCP keys and disabled `websearch` omitted).
- [x] **Step 3:** Adapt `check-generated-tracked.py` to check the new generated list (`.mcp.json`, `.opencode/opencode.json`, `.opencode/agents/*.md`, `AGENTS.md`, `SKILL.md`, `CONSTRAINTS.md`), and update tests that inject ghost/disabled MCP entries or remove generated role cards; run `python3 scripts/agents/test_agents.py` green and `python3 scripts/agents/agents-cli.py sync` twice to prove byte-identical output.
- [x] **Step 4:** Delete `scripts/agents/mcp-links.py` only after a full `check` proves AgentsKit covers its behavior; update `scripts/check.sh` leg descriptions if they mention old files and confirm `python3 scripts/agents/agents-cli.py check`/`check --staged`/`status` work.

### Task 5: Gates, documentation, memory, and license write-back

**Files:**
- Modify: `scripts/check.sh` (only if leg wiring/description changes are needed; keep single leg census), `scripts/agents/test_agents.py`, `AGENTS.md`, `.agents/AGENTS.md`, `.agents/memorys/status.md`, `.agents/memorys/decisions.md` (D66 already written by this plan), `docs/README.md`, `.agents/rules/common/hooks.md`, `.agents/rules/rust/hooks.md`, and any remaining stale references found by grep for `agents/targets.json`, `mcp-links.py`, `opencode_extra_mcp`, `mcpServers`.

**Interfaces:**
- `gate-agents` continues to call `agents-cli.py check`; `skill-lint`, `gate-mcp`, `generated-tracked`, `tree-hygiene`, `inventory`, `rule-ref-lint`, `legacy-conventions`, `mcp-probe` keep their existing entrypoints.
- `scripts/check.sh --list` remains the single leg census; no duplicated AgentsKit check leg unless explicitly added with negative-proof coverage.
- `status.md` open items include: AgentsKit license confirmation before public distribution/pack copy; upstream AgentsKit pin update; future opt-in pack adoption/ruling.

- [x] **Step 1:** Run `rg -n 'agents/targets\.json|mcp-links\.py|opencode_extra_mcp|mcpServers' AGENTS.md .agents scripts docs README.md` and update all remaining stale references; do not rewrite frozen `docs/whitepaper.md` history.
- [x] **Step 2:** Update `.agents/memorys/status.md` with the completed plan/remaining implementation items and license open item while keeping the file under 8,000 bytes; update `docs/README.md` doc map with the new plan link; keep D66 in `.agents/memorys/decisions.md` and regenerate `decisions/INDEX.md`, `AGENTS.md` digest, and `docs/governance/CONTEXT-BUDGET.md` via the normal sync/write commands.
- [x] **Step 3:** Run `python3 scripts/agents/agents-cli.py sync` then `check`; verify second sync is byte-identical and staged `check --staged` passes on a clean staged snapshot.
- [x] **Step 4:** Run `bash scripts/check.sh --strict`, `python3 scripts/agents/test_agents.py`, and `git diff --check`; verify `legacy-gate` optional skip behavior is unchanged and no required leg regressed. Run `python3 scripts/agents/mcp_probe.py local-codegraph` if MCP is provisioned; record optional skip honestly if not.
- [x] **Step 5:** Verify the AgentsKit check returns 0 errors on PolyOrch after Tasks 1-5; inspect `agents-kit check --json` for warnings only (if any) and record them in status.

## 5. Acceptance Criteria

- `.agents/targets.json` schema 3 is canonical; `.agents/agents/targets.json` is gone; `.agents/mcp.json` is schema 2 with explicit PolyOrch command overrides; `websearch` is disabled custom remote; no `opencode_extra_mcp` remains.
- `agents-cli.py sync` runs AgentsKit MCP/role sync then PolyOrch hub generation, is idempotent, and preserves non-MCP `.opencode/opencode.json` keys.
- `.opencode/agents/*.md` are generated, tracked, include read-only downgrade, and pass drift checks; 3 teams have valid YAML frontmatter with existing members/skills.
- `agents-cli.py check` exits 0 with AgentsKit check producing 0 errors and PolyOrch strong gates green; `check --staged` checks a staged snapshot without worktree mutation.
- `scripts/check.sh --strict` is green (existing optional `legacy-gate` skip unchanged); `./polyorch.sh agents`, `./polyorch.sh mcp setup`/`mcp_probe`, and pre-commit entrypoints still work.
- No AgentsKit packs/templates are copied into PolyOrch; license confirmation is recorded as an open item; AgentsKit submodule pin includes the upstream rules-gate fix.
- Existing 38 skills and 84 rules remain authoritative; no replacement of project policy occurs without a new ruling.

## 6. Rollback and Open Items

- **Rollback:** before Task 2, tag/record the baseline; each task ends in a separate commit so `git revert` can restore the previous governance layer. If AgentsKit sync fails parity, restore legacy `targets.json`/`mcp.json` and `mcp-links.py` from the rollback commit; never mix partial schema 2/3 states across commits.
- **Open items (not silently swallowed):**
  - Confirm AgentsKit license before any public redistribution, release archive, or future `packs install` content copy (D66 decision 8).
  - Future opt-in AgentsKit pack/skill adoption (AgentsKit-only rules/skills such as c/shell/sql, accessibility, observability, systematic-debugging, verification-before-completion) requires a new item-by-item ruling and NOTICE/license review (D66 decision 5).
  - Evaluate switching to AgentsKit's generic MCP launcher/catalog and codegraph `1.6.7` only after upstream supports local `.agents/.pixi` resolution, offline provisioning, and browser install parity (D66 decision 3).
  - Full replacement of PolyOrch hub/constraints/memory digest/staged gates depends on future AgentsKit root-marker rendering and `--staged` implementation (D66 decisions 1/6).
