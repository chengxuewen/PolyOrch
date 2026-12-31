# AgentsKit Upstream Feedback and Optimization Plan

> **Relation:** overlapping upstream batches are extended/absorbed by
> [`../agentskit-absorption/PLAN.md`](../agentskit-absorption/PLAN.md) (adjudicated
> 2026-12-31); this plan's upstream intake mapping and per-batch constraints still
> apply.

> **For agentic workers:** REQUIRED SUB-SKILL: Use `executing-plans` (inline) or
> `parallel-subagent-delivery` to implement this plan batch-by-batch after explicit
> user authorization for each upstream change and push. Steps use checkbox (`- [ ]`)
> syntax for tracking.
>
> **Status: adjudicated 2026-12-29; revised after review 2026-12-29;
> Tasks 1-6 implemented in local AgentsKit commits; push and PolyOrch pin/status
> update pending separate authorization.** All seven adjudications were presented
> one at a time in plain text with community/long-term lenses and
> user-adjudicated one by one (7/7 = A). The 2026-12-29 review revision fixes
> branch/PR pin handling, upstream pack-ledger refresh, digest-mode ownership,
> upstream plan intake mapping, and generated-tracked non-git behavior. This plan
> records the rulings and the batched execution work; local commits are not a
> push or release claim.

**Goal:** Feed PolyOrch's reusable agent-governance mechanisms back into the
`tools/AgentsKit` submodule without importing PolyOrch product facts, while keeping
AgentsKit's existing defaults, offline/read-only `check` boundary, Python 3.8+
stdlib-only core, and minimal-maintenance scope.

**Architecture:** Split the feedback into small additive upstream batches:
root-document ownership/budget controls, adapter field-loss diagnostics, optional
structured memory, skill trigger/reference checks, rule reference and mount/MCP
locks, lightweight role/team and generated-output checks plus reusable templates,
and a final PolyOrch pilot close-out. Every batch is opt-in/default-preserving,
lands with upstream tests/docs/ADRs first, then is consumed by bumping PolyOrch's
submodule pin and re-running PolyOrch's governance gates. PolyOrch serves as the
first real consumer (upstream long-range plan LR-4 internal pilot) with explicit
push authorization per batch.

**Tech Stack:** Python 3.8+ standard-library AgentsKit (`tools/AgentsKit`), JSON
schema/config, Markdown templates/docs, stdlib `unittest`, PolyOrch Python/bash
governance gates and Rust workspace gates.

**Baseline:** PolyOrch branch `next` at the plan date; AgentsKit submodule pin
`bff8b607536d15425de6bd409641b1d0d6ca624f` (rebased on upstream `649aecc`, see
D102). Baseline evidence anchors: `docs/governance/agentskit-status.json`,
`.agents/memorys/decisions.md` D102, and the files listed under Baseline Findings.

## Adjudication Ledger (2026-12-29, user-adjudicated one by one)

| # | Decision | Ruling | Key note |
|---|---|---|---|
| 1 | Root-document ownership and budget controls | **A** | Add per-marker ownership/opt-out configuration in `targets.json`, plus compact summary/budget controls; default behavior unchanged |
| 2 | Adapter dropped-field handling | **A** | Add host capability metadata and field-loss diagnostics with configurable policy (warn default, optional body preservation or strict failure) |
| 3 | Structured memory preset and checks | **A** | Optional structured memory templates plus opt-in memory lint (IDs, references, archive/index freshness, digest consistency, size bounds, optional evidence claims); no memory engine/daemon/subcommand tree |
| 4 | Skill trigger ownership and reference/format checks | **A** | Optional trigger ownership matrix and skill checks for strict frontmatter, `@file`/`/skill` references, local paths/links with allowlists and code-block skipping |
| 5 | Rule reference integrity and mount/MCP lock | **A** | Optional rule citation/path checks and host-aware mounted-rule/MCP-router cross-lock; configurable, allowlisted, default off |
| 6 | Governance checks and templates depth | **A** | Only small generic checks (role/team structure, generated-file tracked/not-ignored) enter upstream; gate protocol/C0/negative-proof/evidence/quota patterns ship as reusable templates/docs |
| 7 | Upstream rollout strategy | **A** | Use PolyOrch as the first real pilot; implement small batches in the upstream 0.2→0.3.x→1.0 path, verify each batch in PolyOrch, and push only with explicit user authorization |

## Global Constraints

- **Upstream boundary:** no memory storage engine, daemon, control plane, project
  script runner in `check`, or new command tree; keep `check`/`status` offline and
  read-only; keep Python 3.8+ stdlib-only compatibility.
- **Default behavior:** every new config field, marker rule, diagnostic, and check
  is additive/opt-in; existing projects that do not configure it must produce
  byte-identical output and pass `check`.
- **No product leakage:** do not upstream PolyOrch D-entries, Rust/CMake product
  rules, brand/text gates, PolyOrch-specific paths, or copied pack/template
  content; generic mechanisms only.
- **Contract discipline:** contract-affecting upstream changes get an upstream
  ADR/backlog note before code and stay compatible through 0.3.x; any later
  renaming/removal follows an upstream deprecation window before 1.0.
- **Verification first:** each batch adds failing tests first (including negative
  proof for new checks), updates docs in English and upstream zh-CN mirrors where
  applicable, and records actual commands/results. PolyOrch runs
  `python3 scripts/agents/agents-cli.py check`, `python3 scripts/agents/test_agents.py`,
  and `bash scripts/check.sh --strict` after each pin bump.
- **Authorization:** no upstream commit/push, PolyOrch remote push, tag, or release
  from this plan without explicit user approval for that batch; keep upstream
  `agentskit-status.json` pin/carry records accurate after every pin bump.
- **Pilot discipline:** keep PolyOrch wrapper scripts until upstream parity is
  proven; do not delete project gates or weaken any gate to absorb a new feature.

## Baseline Findings (2026-12-29)

- Upstream `render_root_docs` regenerates `agents-skills`/`agents-memory`/`agents-mcp`
  markers without per-marker project ownership or a byte budget; a PolyOrch sync
  produced a 27,338 B `AGENTS.md`, over PolyOrch's 16,384 B cap, forcing D102's
  marker ownership split (`scripts/agents/hubs-links.py`,
  `scripts/context-budget-check.py`).
- Upstream OpenCode v2 role rendering filters source fields to a fixed allowed set
  and emits no warning when source `tools`/`skills` fields are unrepresentable
  (`tools/AgentsKit/agents_kit/adapters/common.py`); PolyOrch role cards lost
  those fields after sync (`.agents/agents/*.md` vs `.opencode/agents/*.md`).
- Upstream MemoryGate checks only existence/non-empty/symlink for the five memory
  files, while PolyOrch enforces structured IDs, append-only decision chunks/index,
  digest freshness, evidence claims, and budgets (`scripts/check-numbering.sh`,
  `scripts/gate-memory-digest.sh`, `scripts/gate-ruling-evidence.sh`,
  `scripts/context-budget-check.py`, `.agents/memorys/`).
- Upstream SkillsGate validates skill frontmatter/fields and role/team skill
  references but has no trigger ownership matrix, strict YAML escape check,
  `@file`/`/skill`/path checks (`scripts/agents/skills-links.py`,
  `scripts/check-agents-links.py`, `.agents/skills/TRIGGERS.md`).
- Upstream RulesGate checks relative Markdown links and symlinks but not memory-ID
  citations, backticked repo paths, or mounted-rule/MCP-router consistency
  (`scripts/agents/rule-ref-lint.py`, `scripts/agents/gate-mcp.py`).
- Upstream check has core gates/tests/verify/hooks but not optional role/team
  structural lint, generated-file tracked/not-ignored check, or PolyOrch's
  tri-state gate protocol/self-test pattern (`scripts/lib/gate-protocol.sh`,
  `scripts/gate-selftest.sh`, `scripts/agents/agent-lint.py`,
  `scripts/agents/check-generated-tracked.py`).
- Upstream long-range plan defines the 0.2 remediation → 0.3.x contract →
  1.0.0 freeze path and LR-4 internal private-repository pilot
  (`tools/AgentsKit/docs/plans/2026-12-29-long-range-plan.md`).
- In this environment the upstream full test suite has known baseline failures
  unrelated to these changes (old git lacking `worktree list -z`, umask mode
  expectations, self-repo dry-run mode drift; see D102); each batch must compare
  against that baseline and report honestly.

## Upstream Intake Mapping (2026-12-29)

Upstream runs the `0.2.0` remediation plan (Tasks 1-18 in numeric order) before
Horizon 1 contract/interop work and Horizon 2 readiness. Key dependencies in
`tools/AgentsKit/docs/plans/2026-12-29-long-range-plan.md`: LR-1 contract
inventory is blocked by remediation Task 16; LR-2 by remediation Tasks 4/15;
LR-3 by remediation Tasks 9/12/15/17; LR-3A by LR-1/LR-2/LR-3 plus remediation
Task 18; LR-4 pilot by LR-1/LR-2/LR-3 plus remediation Tasks 17-18; LR-5 by
LR-1/LR-2/LR-3/LR-3A/LR-4 plus remediation Tasks 1-18.

This plan does not create a competing upstream plan or renumber existing tasks.
Before coding each batch:

- Add the batch as an upstream backlog/remediation candidate mapped to the
  relevant existing remediation task, LR item, or ADR; do not overlap or skip
  that item's prerequisites.
- Contract/config/schema changes are recorded in LR-1's contract inventory
  (blocked by remediation Task 16) before 0.3.x stabilization/1.0 freeze; pack or
  template additions coordinate with existing content/preset tasks and LR-3A's
  `kit.lock`/ledger refresh rules.
- Upstream owner allocates ADR/plan numbers at landing (0047 and 0048 are
  reserved by the pending memory-switch and remediation Task 17 work); do not
  reserve or duplicate them.
- PolyOrch pin bumps are exploratory consumer evidence until LR-4 prerequisites
  are met; the Task 7 formal LR-4 pilot record closes only after the LR-4
  prerequisites are satisfied or explicitly waived by the upstream owner.

## Per-Batch Workflow (applies to Tasks 1-6)

1. Write/refresh the upstream ADR or backlog/contract note for the batch, record
   its Upstream Intake Mapping target, and record the PolyOrch evidence anchor
   that motivated it.
2. Add failing upstream tests/self-tests first, including a planted-violation
   negative proof for every new diagnostic/check; then implement default-off.
3. Update upstream docs in English and required zh-CN mirrors. If the batch
   touches `packs/` or `templates/`, refresh self-host pack metadata/ledger
   (`packs install --declared`, `.agents/kit.lock`, catalog/preset counts as
   applicable) and run self-host/preset tests; otherwise record ledger refresh as
   not applicable. Run upstream `python3 -m unittest discover -s tests`,
   `PYTHONPATH=. python3 -m agents_kit --repo . check --json`,
   `python3 scripts/check-doc-links.py`, and commit-lint on the proposed commit
   message.
4. Present the verified batch to the user; only after explicit authorization
   commit/push upstream with conventional message + body + actual validation
   results. For the PolyOrch pin to be fetchable, the commit must land on
   `origin/main`; if authorization is for a branch/PR only, do not bump the
   PolyOrch pin until it merges (or explicitly update carry policy with
   `pin_in_remote=false` and verify the boundary gate).
5. When the upstream commit is on `origin/main`, bump `tools/AgentsKit` pin in
   PolyOrch and update `docs/governance/agentskit-status.json` (pin, fetchability,
   `pin_in_remote=true`); if branch/PR-only, leave the PolyOrch pin unchanged and
   record the pending merge in the evidence file. Run PolyOrch `agents-cli.py check`,
   `test_agents.py`, `bash scripts/check.sh --strict`; record the batch in
   `docs/governance/agentskit-upstream-feedback-evidence.md` (create when first
   batch lands) with honest pass/fail/blocked detail. Never leave the boundary
   gate red; do not remove PolyOrch wrappers until post-pilot parity is separately
   confirmed.

## Tasks

### Task 1: Root-document ownership and compact/budget controls

**Upstream scope:** add `targets.json` root-doc ownership controls (per-marker
managed/opt-out or custom marker names) and compact summary/budget controls
(skills summary policy, root-doc size limit diagnostic) plus the single owner of
the memory pointer/compact digest rendering mode. Preserve default output.

**Upstream files (expected):** `agents_kit/config.py`, `agents_kit/model.py`,
`agents_kit/render_docs.py`, `agents_kit/desired.py`, `agents_kit/gates/drift.py`,
`agents_kit/i18n.py`, tests, PROTOCOL/docs/mirrors.

**Upstream acceptance:** projects can leave one or more markers project-owned or
disable root-doc management; generated root docs over configured budget report a
finding; defaults unchanged; negative proof for each new diagnostic.

- [x] **Step 1:** Upstream ADR/backlog note with field names and backward
  compatibility statement; include PolyOrch 27,338 B > 16,384 B evidence.
- [x] **Step 2:** Add failing tests for custom/opt-out marker handling, compact
  digest/summary, and budget warning/error; then implement.
- [x] **Step 3:** Verify upstream tests, check, doc links; prepare commit message;
  request push authorization.
- [ ] **Step 4:** After authorization, push upstream; bump PolyOrch pin; update
  status/evidence; verify PolyOrch check/test_agents/`check.sh --strict`.

### Task 2: Adapter capability metadata and dropped-field diagnostics

**Upstream scope:** expose per-host field capability metadata; emit diagnostics
when source role fields are not represented (e.g., OpenCode v2 `tools`/`skills`);
add configurable policy `warn` (default), `preserve` (render into body where
configured), or `strict` (fail check).

**Upstream files (expected):** `agents_kit/adapters/common.py`,
`agents_kit/adapters/opencode.py` (and sibling adapters), `agents_kit/services/check.py`,
`agents_kit/services/status.py`, `agents_kit/model.py`/config, tests, docs/mirrors.

**Upstream acceptance:** default produces no generated-file change but reports
dropped fields without failing warnings-as-errors by default; strict mode fails
`check`; preserve mode is deterministic and idempotent; PolyOrch sync/check stay
green.

- [x] **Step 1:** Upstream ADR/backlog note and field-policy contract.
- [x] **Step 2:** Add failing tests for dropped fields per host and each policy;
  implement deterministic capability map and diagnostics.
- [x] **Step 3:** Verify upstream tests/check/doc links; request push authorization.
- [ ] **Step 4:** After authorization, push; bump PolyOrch pin; verify and record.

### Task 3: Optional structured memory preset, lint, and digest modes

**Upstream scope:** add opt-in structured memory templates/preset (status,
conventions, decisions with append-only chunks/index convention, pitfalls,
backlog, history-archive) and opt-in memory gate checks (unique IDs, local
citation resolution with allowlist, chunk/index freshness, digest/latest
consistency against Task 1's digest mode, size bounds, optional evidence-claim
lint). Digest rendering mode is owned by Task 1; do not add a parallel renderer
here. No memory engine/daemon or memory CLI subcommand tree.

**Upstream files (expected):** `packs/memorys/`, `agents_kit/gates/memory.py`,
`agents_kit/model.py`/config, tests, docs/10-memory-architecture + mirrors
(`agents_kit/render_docs.py` only if Task 1's digest contract needs a hook).

**Upstream acceptance:** default five-file behavior unchanged; configured
structured mode reports findings with configurable severity; self-tests include
planted duplicate/dangling/archive/digest/oversize failures; pack metadata/ledger
and self-host tests are refreshed for any `packs/memorys/` change; no new runtime
dependency.

- [x] **Step 1:** Upstream ADR/backlog note and structured template contract.
- [x] **Step 2:** Add failing memory gate/template/digest tests; implement opt-in;
  refresh `packs install --declared` metadata, `.agents/kit.lock`, catalog/preset
  counts as applicable, and self-host tests.
- [x] **Step 3:** Verify upstream tests/check/doc links/self-host pack health;
  request push authorization.
- [ ] **Step 4:** After authorization, push; bump PolyOrch pin; verify and record.

### Task 4: Skill trigger ownership and reference/format checks

**Upstream scope:** optional target setting for a skill trigger ownership matrix
(e.g., `TRIGGERS.md` or configured metadata) validating owner existence and
unrouted/duplicate ownership (severity configurable); strict frontmatter escape
check; `@file` and `/skill` reference checks with explicit allowlist; skill-local
relative path/link check with code-block/placeholder skipping.

**Upstream files (expected):** `agents_kit/gates/skills.py`,
`agents_kit/frontmatter.py`, `agents_kit/config.py`/model, tests, docs/mirrors.

**Upstream acceptance:** default skill gate behavior unchanged; opt-in trigger
matrix and reference checks pass PolyOrch and fixture self-tests; planted broken
YAML/reference/duplicate-owner cases fail red then restore green; no false
positives on code blocks/external links.

- [x] **Step 1:** Upstream ADR/backlog note and trigger matrix/check config shape.
- [x] **Step 2:** Add failing tests for trigger ownership, strict frontmatter,
  `@file`, `/skill`, and local path/link checks; implement.
- [x] **Step 3:** Verify upstream tests/check/doc links; request push authorization.
- [ ] **Step 4:** After authorization, push; bump PolyOrch pin; verify and record.

### Task 5: Rule reference integrity and mounted-rule/MCP lock

**Upstream scope:** opt-in configurable citation checks in rules (local memory/
decision IDs with allowlist), backticked repository path checks, relative link
checks extended if needed, and host-aware mounted-rule check (configured host
`instructions[]`/rule delivery paths exist; optional MCP-router rule ↔ enabled
MCP server cross-lock with configurable rule path).

**Upstream files (expected):** `agents_kit/gates/rules.py`,
`agents_kit/gates/mcp.py` (or a new gate), `agents_kit/config.py`/model, tests,
docs/mirrors.

**Upstream acceptance:** default checks unchanged; configured checks skip
external links/code fences/allowlisted historical IDs; planted dead path/citation,
missing router/rule/server, and unmounted rule cases fail red then restore green;
multi-host behavior is capability-aware/closable.

- [x] **Step 1:** Upstream ADR/backlog note and config shape for citation/allowlist
  and mount/MCP lock.
- [x] **Step 2:** Add failing fixture tests; implement capability-aware checks.
- [x] **Step 3:** Verify upstream tests/check/doc links; request push authorization.
- [ ] **Step 4:** After authorization, push; bump PolyOrch pin; verify and record.

### Task 6: Lightweight governance checks and reusable templates

**Upstream scope:** optional role/team structural lint (required fields, member/
lead existence, configurable acceptance-line check) and optional generated-file
tracked/not-ignored check; ship reusable docs/templates for tri-state gate
protocol, executable constraints with observed negative proof, claim/evidence
lint, and quota/config patterns without integrating a project gate runner into
`check`. The generated-tracked check is opt-in and uses local read-only git
queries (`ls-files`/`check-ignore`) only in a git worktree; when enabled outside
a git repo/worktree or without git, it must report an explicit finding/config
error (never silently pass), while `check` stays offline/read-only.

**Upstream files (expected):** `agents_kit/gates/skills.py` or new optional gate,
`agents_kit/services/check.py`, `templates/` or `packs/`, docs/mirrors, tests.

**Upstream acceptance:** optional checks default off; planted role/team and
generated-tracked fixtures fail red/green; non-git/unavailable-git case is
explicitly tested and never silently green; pack metadata/ledger and self-host
tests are refreshed for any `packs/` change; templates/checklists copied into
docs/packs are link-valid and contain no PolyOrch product text; PolyOrch can keep
its own gate protocol unchanged.

- [x] **Step 1:** Upstream ADR/backlog note; decide template location and
  opt-in config; list which checks stay project-owned and define non-git behavior.
- [x] **Step 2:** Add failing tests for optional role/team, generated-tracked,
  and non-git/unavailable-git behavior; implement; add templates/docs; refresh
  `packs install --declared` metadata/ledger if `packs/` changes.
- [x] **Step 3:** Verify upstream tests/check/doc links; request push authorization.
- [ ] **Step 4:** After authorization, push; bump PolyOrch pin; verify and record.

### Task 7: PolyOrch pilot close-out and upstream handoff

**Scope:** run the PolyOrch consumer validation after Tasks 1-6 (or per completed
batch), record real consumer evidence, update upstream backlog/contract inventory,
and decide which PolyOrch wrapper scripts can be retired only after parity is
proven. Formal LR-4 pilot closure follows the Upstream Intake Mapping
prerequisites (or an explicit upstream owner waiver); earlier batch evidence is
recorded as exploratory consumer validation, not LR-4 completion.

- [ ] **Step 1:** Record pilot matrix in upstream sanitized record and PolyOrch
  `docs/governance/agentskit-upstream-feedback-evidence.md`: commands, exit codes,
  upstream version/pin, gaps, blocked/failed items, no product names/paths.
- [ ] **Step 2:** Update upstream `0.3.x` contract inventory/deprecation notes and
  PolyOrch `agentskit-status.json` (pin, fetchability, carry policy).
- [ ] **Step 3:** Re-run PolyOrch full gates (`agents-cli.py check`,
  `test_agents.py`, `check.sh --strict`, relevant Rust/CI gates if touched);
  record actual results.
- [ ] **Step 4:** Present remaining gaps/open items and request separate
  authorization for any further upstream/main push or release action; do not
  claim 1.0 readiness or public release from this plan alone.

## Acceptance Criteria

- All seven rulings are implemented only as additive/opt-in capabilities; default
  AgentsKit output and checks remain backward compatible for projects that do not
  configure them.
- Every new check/diagnostic has a negative proof observed red then restored green
  and appears in upstream tests; docs (EN + required zh-CN mirrors) and contract
  notes are updated.
- PolyOrch consumes each upstream batch via a tracked pin bump with
  `agents-cli.py check`, `test_agents.py`, and `bash scripts/check.sh --strict`
  green (or honest blocked/failed report with no gate weakening).
- No memory engine/daemon/control plane, no new memory CLI tree, and no PolyOrch
  product facts are added to upstream.
- Every upstream push is separately explicitly authorized; no tag, release, or
  public publication is implied.
- Pilot evidence is recorded with actual commands/results and limits.

## Open Items / Deferred Decisions

- Exact upstream field names, diagnostic codes, and schema shapes for Tasks 1-6
  are TBD until each upstream ADR/backlog note is written and accepted.
- Which host capabilities can be represented generically (especially mounted-rule
  checks across OpenCode/CodeBuddy/Qoder) is TBD; host-specific behavior must
  remain opt-in/closable.
- PolyOrch wrapper retirement (e.g., custom hub/trigger/memory/tool-routing
  scripts) is deferred until each batch is proven in the pilot and separately
  approved; no deletions before parity.
- Upstream full-suite environment failures noted in Baseline remain; batch
  verification must distinguish pre-existing failures from regressions.
- Upstream 0.3.x deprecation window and 1.0 contract freeze remain governed by
  upstream's long-range plan; this plan does not take a 1.0 or release decision.
- Tasks 1-6 are implemented in local AgentsKit commits; no upstream push,
  PolyOrch pin bump, evidence write-up, or release is made until separately
  authorized.
