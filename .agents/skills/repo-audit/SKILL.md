---
name: repo-audit
description: Whole-repo 10-domain engineering audit + eight-asset governance inventory (2D) + increment table (3D) + gatekeeper pass + ecosystem scan.
---

# repo-audit — Whole-Repo Engineering Audit + Ecosystem Scan

> Two-tier scan (Quick daily / Full deep) across **10 engineering domains**, an eight-asset
> governance inventory (2D), an increment table (3D), quality scoring, security-audit gate.
> Governing principle: **gates-first** -- this repo runs its full governance gate chain in `bash scripts/check.sh --strict` (live count: `bash scripts/check.sh --list`) and the product gate in `bash scripts/gate.sh`; the scan never re-checks by hand
> what a gate proves. The scan (a) verifies every surface HAS an enforcement owner,
> (b) runs gap checks where no gate exists, (c) spends deep analysis only where judgment is needed.
> Reference precedents: [autoskills](https://github.com/B143KC47/autoskills), [agent-skill-discovery](https://github.com/ericgandrade/claude-superskills), [skill-update-team](https://github.com/franktsai2008-eng/skill-update-team), [agent-self-audit](https://github.com/Xxt-XN/agent-self-audit).

## Trigger Conditions

- The user says "优化 agents" / "审计 .agents" / "扫描生态" / "找新技能" / "全面体检" (optimize agents / audit .agents / scan ecosystem / find new skills / full checkup) <!-- c1:allow:trigger -->
- `/repo-audit` -- pops up the mode-selection menu
- `/repo-audit quick` -- fast scan (default)
- `/repo-audit full` -- deep scan (auto-escalated on first run or after >5 Quick runs)
- `/repo-audit report` -- view the last scan report
- `/repo-audit <domain>` -- single-domain deep dive (skills|rules|mcp|scripts|docs|reference|cli|tests|structure|naming)
- (alias `/ecosystem-scan ...` was retired; use `/repo-audit`)

## The 10 Audit Domains

| # | Domain | Surface | Enforcement owner (gates) | The scan adds |
|---|--------|---------|---------------------------|---------------|
| 1 | **skills** | `.agents/skills/` | skill-lint (AgentsKit `skill_lint` strict), gate-agents (`SKILL.md` registry, SKILLS-INDEX) | duplicate detection, community comparison, utilization |
| 2 | **rules** | `.agents/rules/` | AgentsKit rule_lint, gate-i18n, agents-links, gate-agents | semantic dedup, runnable-command check, quality |
| 3 | **mcp** | `.agents/mcp.json`, `.mcp.json`, host mirrors, `scripts/agents/mcp-*` | AgentsKit rule_lint/mcp gate (server/rule lock), agents-cli check, gate-agents | launcher portability, pin drift, per-host parity |
| 4 | **scripts** | `scripts/` (py/sh) + root front doors | scripts-lint (`bash -n` / `ast.parse`) | orphan detection (not referenced by gates/docs/front door), CRLF/LF consistency, shebang + exec bits |
| 5 | **docs** | `docs/` (`README`, architecture, derived/, modules/, plans/, reference/) | doc-links, check-promises, doc-recon, context-budget | cross-reference audit; numbering HOLES detected here, numbering SEMANTICS hand off to doc-audit dimension 3 |
| 6 | **reference** | `docs/reference/` (externally sourced profiles; `.refinfo/` is read-only local corpus) | C2 sourcing review; `check-promises` path check | provenance/freshness anchors; no `book/` tree exists in PolyOrch |
| 7 | **cli** | `polyorch.sh` + `scripts/` entry points (`check.sh`, `gate.sh`, `ctest.sh`, `agents/`, `mcp`) | entry (`scripts/check-entry.sh`), scripts-lint | USAGE<->forwarded task parity, front-door discoverability |
| 8 | **tests** | `tests/cases/`, `tests/fixtures/`, examples, ctest registry | tests/run.sh, scripts/ctest.sh, legacy-gate | orphaned tests, registry<->examples consistency, dual-mode (human/ctest) coverage |
| 9 | **structure** | repo tree | manual | AGENTS.md STRUCTURE tree vs `ls` drift, root pollution (unexpected top-level dirs), territory ownership (`build/` `target/`) |
| 10 | **naming** | files, tasks, branches | scripts-lint + manual (partial) | case-collision detection, task-name style consistency, kebab-case adherence, mixed line-ending detection |

**Reading the table**: if the enforcement owner is green, that domain's mechanical health is proven -- do not re-audit it.
The scan's local value concentrates in domains 4, 9, 10 (thin/no gate coverage), domain 6's external-source provenance (C2 needs a primary source), and the judgment checks of 1-3, 5-8.

**Agents/teams substrate**: PolyOrch now has `.agents/agents/` (6 roles), `.agents/teams/`
(3 team files), `.agents/targets.json`, and `.agents/mcp.json`; the AgentsKit `governance_lint` gate and the `quotas`
leg enforce the role/team/MCP caps. They are inventoried in 2D (the experts and teams rows),
not duplicated as an 11th domain.

## Entry Menu

With no arguments, pop up:

```
[1] Quick Scan -- 10-domain fast audit (< 30s)
[2] Full Scan -- deep audit + community sync + security gate (3-5min)
[3] View Report -- view the last scan results
[4] Quick Fix -- auto-fix LOW/MEDIUM issues (non-interactive; NEVER touches
                 .agents/memorys/decisions.md or status.md history -- report only)
[5] Domain dive -- deep-scan one domain (see Trigger Conditions)
```

## Two-Tier Modes

| Feature | Quick | Full |
|------|:-----:|:----:|
| Local audit | 1 fast check per domain (10) | deep checks per domain (24 items) |
| External scan | 3-5 known high-star repos | websearch + GitHub search + practice scan (2C, 5 lanes) |
| Scoring | 3-dimension fast | 5-dimension full scoring |
| Security audit | none | 6 safety checks |
| Duration | < 30s | 3-5min |
| Trigger | `/repo-audit` | `/repo-audit full` or >=5 Quick runs |

---

## Phase 1: Quick Scan (default)

### 1A: Local fast audit (10 items, one per domain)

```
1. skills:    every SKILL.md has name + description frontmatter; directory table covers all
2. rules:     conventions/decisions/pitfalls numbering contiguous; no orphan rule files
3. mcp:       every instructions file referenced by the host configs exists; pins present
4. scripts:   `bash -n` all *.sh, `ast.parse` all *.py -- zero syntax errors
5. docs:      read the LAST gate output for doc-links/check-promises/doc-recon/context-budget (do not hand-check; re-running the full gate is slower)
6. reference: every externally sourced claim in docs/reference/ carries a primary source (C2); `.refinfo/` stays git-ignored/read-only
7. cli:       `polyorch.sh` USAGE matches its static commands and `.agents/pixi.toml` tasks; `entry` leg green; `.sh`/`.bat` activation trio sets equal
8. tests:     every registered ctest entry has a live case under tests/cases/ (spot-check 5)
9. structure: AGENTS.md STRUCTURE tree top-level dirs == actual `ls` (drift = finding)
10. naming:   no case-variant filename collisions in .agents/ and docs/; no mixed EOL in docs/ / .agents/
```

### 1B: External fast scan

Search 3-5 known high-star repos:
- VoltAgent/awesome-agent-skills (index)
- addyosmani/agent-skills (engineering skills)
- ECC/affaan-m everything-claude-code (full-stack configs)

Fetch READMEs with `webfetch`; 3-dimension quick scoring: tech-stack fit / already-present-in-project / quality.

### 1C: Quick output

```
🟢 No issues -- N checks passed, no deep scan needed
🟡 Found N items worth attention (CRITICAL/HIGH/MEDIUM/LOW ladder, matching code review) -- recommend /repo-audit full
```

---

## Phase 2: Full Scan

### 2A: Local deep audit (24 items across 10 domains)

| Domain | Deep checks |
|--------|-------------|
| skills | duplicate detection; community comparison; utilization vs install count; frontmatter quality |
| rules | semantic dedup; runnable-command verification; cross-reference integrity; staleness |
| mcp | launcher portability matrix (per-host cwd); pin vs installed drift; single-source consistency |
| scripts | orphan candidates (referenced by nothing); duplicated logic; CRLF/LF mix; arg convention consistency; error-message convention (`GATE-* ✗` shapes) |
| docs | dead-link detection; §N/PIT/D numbering contiguity; glossary consistency; doc-recon stale-copy check |
| reference | primary-source anchors fresh; no prose copy from `.refinfo/` without C2 source; externally sourced claims verified |
| cli | full USAGE parity both shells; task-advertising drift; exit-code convention |
| tests | registry<->example bidirectional completeness; dual-mode entry coverage; golden-file freshness |
| structure | territory ownership audit; gitignore gaps; generated-vs-canonical tree diff |
| naming | case-collision scan; naming-convention adherence per file type; branch/tag style |

### 2B: External deep scan

#### Search strategy (4 parallel lanes)

1. **Known repos**: anthropics/skills, addyosmani/agent-skills, VoltAgent/awesome-agent-skills, ECC/affaan-m, superpowers
2. **High-star discovery**: `websearch: "github opencode skills popular stars"`
3. **Tech-stack specialization**: `websearch: "best AI agent skills for Rust/TypeScript/DevOps github"`
4. **MCP search**: GitHub MCP-server repos (codegraph/LSP/browser/doc tooling)

#### Scoring system (5 dimensions, max 10)

| Dimension | Weight | Criteria |
|------|:---:|------|
| **Fit** | 0.30 | tech-stack match (Rust/TS/DevOps/Web) |
| **Trust** | 0.20 | repo stars + owner reputation + LICENSE |
| **Track-record** | 0.20 | proven real-world use (not auto-generated) |
| **Freshness** | 0.15 | last update (deduct if >180 days stale) |
| **Specificity** | 0.15 | focused content vs generic talk |

**Sanity Gate**: any Trust < 2, or unreadable content -> discard outright.

#### Security-audit gate (Full mode, before install)

| Check | Severity | Content |
|--------|:---:|------|
| repo-trust | **block** | stars, owner reputation, LICENSE, not archived |
| code-review | **block** | no `curl \| sh`, no `eval()`, no unauthorized file access |
| permissions-scope | **block** | no global filesystem access, no sudo |
| dependency-audit | warn | dependency audit, CVE check |
| data-exfil | **block** | no unauthorized data transmission |
| freshness | warn | recent commits < 180 days |

- any **block** -> reject
- any **warn** -> warning + confirmation required
- all pass -> SAFE

### 2C: Practice scan -- study HOW other projects work (Full mode)

2B asks "what can we install?"; 2C asks "how do the good repos DO it?". Five
sub-lanes, each producing **pattern cards** (adoptable practices, not artifacts):

| Lane | Looks at | Example questions |
|------|----------|-------------------|
| P-1 workflow / ci-gate design | gate layering, ratchet floors, failure policy, release flow | how do mature repos split fast/slow gates? do they ratchet coverage floors? |
| P-2 documentation system | docs-as-code, audit loops, decision-record formats | how do others mark superseded decisions? do they run doc audits? |
| P-3 repo structure / naming | tree conventions, ownership territories, generated-dir policy | how do others fence generated output? who documents hidden dirs? |
| P-4 tooling choices | task runners, env/lock strategy, auxiliary tooling | what do Rust-heavy repos pair with pixi-style envs? |
| P-5 product form | shipped agent products: packaging, routing, permission dialect, local config precedence | how do agent products package experts? how do they route by category? how is read-only expressed? |

**P-5 observation targets** (mechanism only, never content; adapt to THIS repo's
ecosystem -- the reference-side WorkBuddy/oh-my-openagent examples stay there):

| Target | Mechanism to collect |
|--------|----------------------|
| CodeBuddy (in use here) | project-level vs user-level dirs, frontmatter dialect, read-only permission expression |
| opencode (in use here) | `instructions[]` hand-maintained face vs the generated `mcp{}` projection |
| `.omo/` local config | source-priority probe: locally installed config > official docs > third-party articles |
| VoltAgent collections | the category taxonomy itself (do NOT port role counts) |

**P-5 guardrails**: (1) CSR trap -- client-rendered doc sites return an empty shell to
plain fetch; render first, then extract. (2) Borrow mechanism, not content. (3) Fit --
a pattern conflicting with the constitution (C1 English / append-only memorys /
gates-first) is `rewrite-to-fit` or discard. (4) Source priority -- locally installed
config outranks official docs; the reference precedent is a local measurement overturning
an official "7 categories" claim (measured 8).

**Pattern card** (the unit of output):

| Field | Content |
|-------|---------|
| Pattern | one-line name |
| Source | repo + path (file:line where readable) |
| Here | this repo's current state: have it / lack it / do it better |
| Fit | compatibility with this repo's constitution (C1 English, append-only memorys, gates-first) -- a pattern that violates them is rewrite-to-fit or discard |
| Cost | adoption effort (lines / gates / process change) |
| Verdict | adopt (P1) / consider (P2) / discard |

**Scoring**: reuse the 5-dimension table; Fit judges constitutional compatibility
instead of tech-stack match. **Security**: patterns introduce no code, so the
code/permission/exfil checks are n/a; repo-trust and freshness still apply before
a pattern is worth reading.

**Relay**: a P1 pattern that needs deep study is archived under `.refinfo/` (git-ignored,
read-only local corpus; never edit or `git add` it) and distilled into a `docs/reference/`
profile under `docs/reference/` -- repo-audit discovers and triages. Before citing a tracked
reference profile, record its provenance anchor/pin in the citing row; `.refinfo/` snapshots are
one-shot snapshots cited at their recorded pin.

### 2D: Eight-Asset Governance Inventory (Full mode)

The 10 domains audit engineering health; 2D inventories the governance asset classes.
Each class splits a **mechanical column** (proven by an existing gate -- never
re-implement) and a **judgment column** (give a conclusion). Mechanical cells cite the
gate; a class with no gate is a coverage hole fed to 3D. PolyOrch carries all eight
classes: the six asset classes plus experts (roles) and teams.

| Asset | True source | Mechanical (gate/script) | Judgment (conclusion) |
|---|---|---|---|
| skills | `.agents/skills/*` | skill-lint (AgentsKit `skill_lint` strict, incl. TRIGGERS coverage), gate-agents SKILLS-INDEX | duplicate? promote or retire? |
| rules | `.agents/rules/**` | AgentsKit rule_lint, gate-i18n, agents-links, gate-agents | semantic dup? stale? |
| constraints | `CONSTRAINTS.md` (generated from `.agents/templates/CONSTRAINTS.md` + `scripts/check.sh --list`) | gate-agents (`repo_templates` drift check) | bypassable? |
| config | `.agents/targets.json` / `.agents/mcp.json` / `scripts/agents/mcp-servers.json` / `.opencode/opencode.json` | gate-agents (single source + projection), AgentsKit rule_lint/mcp check | over-configured? |
| scripts | `scripts/**` + `polyorch.sh` | scripts-lint (`bash -n`/ast.parse), scripts/** self-tests | merge? missing gate? |
| MCP | `.agents/mcp.json` + pins + `.mcp.json` | AgentsKit rule_lint/mcp gate, agents-cli check, mcp-probe (handshake/browser) | worth installing? permission scope? |
| experts | `.agents/agents/*.md` | AgentsKit governance_lint (frontmatter + acceptance), quotas (role cap) | role blast radius / overlap? |
| teams | `.agents/teams/*.md` + `routing.md` | AgentsKit governance_lint (members exist), quotas (members <= 4) | routing clarity? |

**Substrate six-dimension lens** (judgment overlay): cross-map the eight assets onto
tool / memory / reasoning / policy / context / coordination. `memory` has no 2D home
-> report the hole as a 3D candidate; widening the asset list is a design decision
requiring user ruling -- do not self-expand the taxonomy.

**Enforcement coverage**: classify each constraint prose-only vs mechanically enforced
(gate / host permission); output the coverage ratio + the prose-only list. The
"coverage hole, not a pass" red flag is this table's input, not its conclusion.

**memorys bloat note** (report-only): size proxy (wc/bytes; the 8000-byte status.md
budget is the live example) + stale entries (superseded but unarchived). Never prune
(append-only iron rule). Ownership split with doc-audit: repo-audit owns size +
staleness; doc-audit owns duplication + conflict coverage + growth rate; a finding is
counted once with an owner tag. Numbering / cross-reference self-consistency belongs
to doc-audit.

---

## Phase 3: Synthesis & Recommendation

### Gatekeeper pass + dismissal log (shadcn/improve pattern)

Before the report ships, re-verify every finding against its cited evidence yourself
-- remove false positives and RECORD each dismissal with its reason in the repo-audit
paragraph (3C). The next audit consults past dismissals BEFORE re-investigating: the
same false positive is checked once, ever.

### 3A: Cross-comparison

- multiple sources recommending the same content -> +2 points
- tech-stack mismatch but portable pattern -> annotate "rewrite-to-fit"
- 2C pattern cards and 2B install candidates are ranked in one P1/P2 list, typed
  (install / pattern) so a P1 pattern and a P1 skill never compete for the same slot

### 3B: Output format

```markdown
## Ecosystem Scan Report -- {date}

### 🟢 Phase 1: Quick (N passed)
### 🔴 Phase 2: Full Local Audit (M issues found, by domain)
### 🟡 Phase 2: External Scan (K recommendations)
### ❌ Rejected (L items)

#### Per-domain verdict
| Domain | Enforcement | Finding | Action |
|--------|-------------|---------|--------|

#### P1: Strongly recommended
| # | Item | Source | Score | Security | Effort |
|---|------|------|:---:|:---:|:---:|

#### P2: Worth considering
| # | Item | Source | Score | Security | Effort |
|---|------|------|:---:|:---:|:---:|

#### Patterns (2C)
| # | Pattern | Source | Here | Fit | Cost | Verdict |
|---|---------|--------|------|------|------|---------|

#### Governance increments (3D)
| Asset | Current | Gap | Candidate | Landing | Gate |
|-------|---------|-----|-----------|---------|------|

#### Rejected
| Item | Reason | Security |
|------|------|:---:|
```

### 3D: Governance Increment Table (candidates, not a schedule)

Output format that feeds PLAN directly:

| Asset | Current | Gap | Candidate (source + pattern) | Landing (specific file) | Gate (new/reuse) |
|---|---|---|---|---|---|

**Hard rule**: missing Landing OR Gate -> the row demotes to backlog; writing "no
gate" must attach a reason. 3D gives suggestions; it never replaces PLAN scheduling
and it never modifies files. (The reference project pairs this table with per-round and quota
columns from its batch/quota governance; this repo has neither institution, so those
columns are n/a here -- do not import the quota numbers.)

**Evolution proposal card**: a candidate row with ruling value upgrades to a
proposal card -- add "2-3 options + recommendation" and "source evidence" columns,
plus a strategy tag {harden, repair-only, innovate} (default harden; innovate must
name the new judgment path) and a pre-registered recheck criterion (gap anchor +
baseline + closure command + verification round; may only cite existing gates/audit
rows, no invented metrics). A row without options is a finding, not a proposal --
stays in backlog. Proposal cards enter PLAN only after maintainer ruling.

**Proposal-card meta audit** (self-check on 3D output): sample cards for completeness
-- options / recommendation / evidence / landing+gate / strategy tag / recheck
criterion. A card missing a required field demotes to backlog.

### 3C: Persistence

Record scan results in `.agents/memorys/status.md` (a fixed "repo-audit" paragraph -- the memorys
surface is a fixed four-file set, and new files change the agent-links sync face; keep the text English, C1/C4):
- each scan's findings, scores, decisions; the next scan first checks whether last time's issues were fixed
- the Quick-run counter lives in the same paragraph
- >=5 Quick runs -> automatically suggest Full
- **gap closure rate**: when a previous 3D table exists, report closure against its
  pre-registered criteria (closed / previous gaps); unclosed -> flag for
  lesson-review, re-propose or drop next round
- **dismissal log**: every false positive caught in the gatekeeper pass is recorded
  here with its reason; the next audit consults past dismissals before re-investigating

---

## Team-mode configuration (Full scan only; Quick runs in the main session)

Execution engine: `expert-panel-review` (isolation discipline, the no-team-tools
sequential track, freeze-then-merge, and handing conflicts to
`adjudication-walkthrough`). This section defines only the repo-audit domain
roster -- the per-domain division of labour across the 10 domains, not adversarial
roles, so the engine's mandatory core two need not be instantiated as separate
members; dedupe, severity ordering, and conflict escalation still follow the
engine's merge pass. On a host without team tools, run the roster as the engine's
sequential track: each domain freezes its own findings with `file:line` evidence
before the next domain starts. 2D/3D and the gatekeeper pass belong to the main
session's synthesis, not to a member.

```
member 1: structure-analyst (deep) -- domains 9+10 + scripts syntax sweep
member 2: content-auditor (deep)   -- domains 1+2+5 (skills/rules/docs content)
member 3: platform-auditor (deep)  -- domains 3+6+7+8 (mcp/reference/cli/tests)
member 4: repo-audit scanner (deep) -- Phase 2B external, 4 lanes parallel
member 5: security-auditor (deep)  -- Phase 2B security audit
member 6: synthesizer (deep)       -- Phase 3 synthesis (waits for 1-5; usually the main session)
```

## Community references

This skill's composite design borrows from the following community precedents:

| Precedent | Pattern borrowed |
|------|-----------|
| [autoskills](https://github.com/B143KC47/autoskills) | 5-dimension scoring system, Sanity Gate, persistent memory |
| [agent-skill-discovery](https://github.com/ericgandrade/claude-superskills) | two-tier scope (installed / repo), platform detection |
| [skill-update-team](https://github.com/franktsai2008-eng/skill-update-team) | security-audit gate (6 checks), score weighting |
| [agent-self-audit](https://github.com/Xxt-XN/agent-self-audit) | Quick/Full two-tier design, auto-escalation |
| [claude-ecosystem](https://github.com/melodic-software/claude-code-plugins) | meta-skill architecture, audit agents, component health |
| [skill-optimizer](https://github.com/hqhq1025/skill-optimizer) | skill lifecycle (miner -> personalizer -> generalizer) |
| [large-codebase-audit](https://github.com/MJWNA/large-codebase-audit-skill) | multi-surface AI-layer audit, aligned with Anthropic best practices |
| [shadcn/improve](https://github.com/shadcn/improve) | gatekeeper pass with a false-positive dismissal log; reconcile-before-start |

## Adapting to any project

Replace the variables:
```
- tech stack: CMake helper surface + CMake case suites -> {your tech stack}
- agent platform: OpenCode -> {your platform}
- rules path: .agents/ -> {your rules path}
- toolchain manager: `.agents/pixi.toml` governance env -> {your toolchain manager}
- memory path: .agents/memorys/ -> {your memory path}
- gate list: `scripts/check.sh --list` + `CONSTRAINTS.md` -> {your gate list}
- entry docs: AGENTS.md + docs/architecture.md + CONSTRAINTS.md -> {your entry docs}
```

## Boundary with doc-audit

- **repo-audit** (this skill): audits the **whole engineering surface** (10 domains above), inventories
  the eight governance assets (2D), emits increment candidates (3D), and scans the
  **external** ecosystem for adoptable content (2B/2C).
- **doc-audit**: audits **project documentation** consistency (architecture/design/decision records) in depth;
  it already carries the "Division of labor with repo-audit" table.
- Rule of thumb: adopting/optimizing skills or rules, or a periodic whole-repo checkup -> this skill;
  docs/architecture consistency deep-dive -> `doc-audit`.
- **Governance boundary**: 3D only emits candidates, never schedules and never modifies
  files; execution of an adopted candidate belongs to the normal PLAN/review flow.
  repo-audit finds + judges + inventories + emits increments. Memory ownership split
  with doc-audit: size + staleness here; duplication + conflict + growth rate there.

## Rationalizations (anti-excuse)

| Excuse | Rebuttal |
|--------|----------|
| "more skills = better" | AI-slop skills dilute routing; adopt only high-fit, safe ones. |
| "skip the security gate, it's a popular repo" | Popularity is not safety; run the 6 checks. |
| "one quick scan is enough" | Quick misses duplicates/security; escalate to Full periodically. |
| "the gates are green, nothing to scan" | Gates prove mechanical health per surface; they do NOT prove coverage (a surface without a gate is invisible), nor naming/structure/duplication quality -- that is exactly the scan's gap analysis. |
| "audit .agents only, the rest is product code" | Scripts, CLI, tests and tree structure ARE the agent system's execution surface -- the incidents that motivated this split lived outside .agents/. |
| "add a domain for the reference role tree so the matrices match" | A domain with no substrate is an always-SKIP paper gate -- exactly the shape this repo rejects; absence is recorded, not simulated. |

## Red Flags

- Installing a skill without the security gate.
- A skill whose frontmatter lacks name/description.
- Duplicated skills competing for the same trigger.
- No record of the scan result in memory.
- A domain in the matrix whose enforcement owner column is empty AND has no scan finding -- that is a coverage hole, not a pass.
- A 3D row with an empty Landing or Gate cell shipped as a recommendation instead of demoting to backlog.

## Verification (evidence)

- The scan report with per-domain verdict, per-item score + security verdict.
- `GATE-SKILLS`, `check-agents-links.py`, and the gate-agents SKILLS-INDEX cover every skill (inventory consistent); `bash scripts/check.sh --strict` green (live count via `bash scripts/check.sh --list`).
- 2C pattern cards cite source repo + path and pass the constitutional Fit check.
- Gap findings cite file:line and name the enforcement owner that should own them.
- 2D: every mechanical cell cites a real gate or script; a class with none is reported as a coverage hole feeding 3D, never silently filled.
- 3D: a sample of 5 rows has Landing and Gate non-empty; removing either column makes the report fail.
- A P-5 pattern card carries all six fields and its Fit cites this repo's constitution.
- The dismissal log exists whenever the gatekeeper pass removed at least one finding.
