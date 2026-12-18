# PolyOrch Agent Governance Port — PLAN

> Status: **plan of record — adjudicated one by one by the user, 2026-12-18; P1-P3 governance core executed on branch feat/agent-governance-port (D52)**  
> Date: 2026-12-18  
> Analysis baseline: PolyOrch `main` at `d579880` (working tree clean at analysis time)  
> Sources: `/home/ubuntu/Documents/OpenDIADS` (governance mechanism reference), `/home/ubuntu/Documents/OpenDIADS/.refinfo/**` (read-only donor reference checkouts), and the current PolyOrch tree.  
> Scope: agent-governance surface only — `.agents/`, `.opencode/`, `scripts/agents/`, gate scripts, hooks, CI, skills, rules, memory, roles, teams, MCP, conventions, templates. **No product changes**: `cmake/`, `tests/cases/`, examples' product behavior, and `docs/` product prose are out of scope except generated governance inventories and this plan.

---

## 0. Executive summary

1. **Port the mechanism from OpenDIADS, then complete it from the donor library.** OpenDIADS has already converged the governance stacks of the donor projects into a working system:
   - `.agents/` is the single source; host layers (`AGENTS.md` regions, `CONSTRAINTS.md`, `SKILL.md`, `.mcp.json`, `.opencode/opencode.json` `mcp{}`) are generated.
   - Modular generator (`agent_common.py`, `agents-cli.py`, `hubs-links.py`, `mcp-links.py`, `skills-links.py`, `gate-mcp.py`, `agent-lint.py`, `mcp_cli.py`, `mcp-launch.sh`, `mcp-serve.mjs`, `test_agents.py`), **not** the 1157-line monolithic `cli.py` from the largest donor.
   - Canonical MCP registry with pinned versions, launcher, lifecycle CLI and two-way `gate-mcp` lock.
   - 46-leg tri-state gate registry (`scripts/check.sh`, `gate-protocol.sh`, `gate-runner.sh`, `gate-selftest.sh`).
   - 33 skills with a single-owner `TRIGGERS.md`, strict frontmatter validation, and skill lint.
   - Context budgets (instructions <= 64 KiB, `status.md` < 8,000 B, `AGENTS.md` <= 16 KiB, decision chunk archive and index) with negative fixtures.
   - 9 roles + 3 teams + `agent-lint` in OpenDIADS; PolyOrch will derive its own smaller surface-based set.
   - `pre-commit` (staged-index check without rewriting the worktree), `commit-msg`, and a strict CI mirror.
2. **PolyOrch's biggest measured gap is resident-context budget.** `.opencode/opencode.json` currently loads 16 `instructions[]` entries totalling **134,079 B** vs OpenDIADS' 29,807 B (cap 65,536 B); `status.md` is **57,633 B** (cap 8,000 B), `edit-safety.md` **30,828 B** (OpenDIADS keeps 4,673 B resident plus 32,400 B on-demand detail). PolyOrch also lacks generator, MCP registry and lifecycle, trigger matrix, roles/teams, hooks, CI and the gate registry.
3. **Do not copy donor product/domain content.** MediaServo's WebRTC/SFU/weaknet/mediasoup material, AUDESYS/weftik industrial `ref-*` skills, OpenDIADS' compiler/RTE/GJB/MISRA gates, donor Chinese configuration files/internal gateway addresses, and legacy NocoBase material must be rejected or sanitized. PolyOrch `C1`-`C6` remain binding (especially C4 English artifacts, C5 vendored Xmake skills, C6 sibling-project anonymity) and `.refinfo` stays read-only.
4. **All adjudications are ruled (2026-12-18, one by one):**
   - Skills: full adapted set (OpenDIADS 33 skeleton + PolyOrch existing 10 + donor `openspec` gaps + generic increments; domain skills rejected).
   - MCP: all enabled — codegraph, playwright, serena — plus clangd / CMake LSP; the governance pixi environment lives at `.agents/pixi.toml` (explicit `--manifest-path`; no root `pixi.toml`) for serena; Playwright Chromium provisioning and a real navigation probe are included.
   - Commit shape: adopted for **new commits only** (hook + CI range; history untouched).
   - Memory migration: full — slim status digest, history archive, backlog, decision chunks + index; keep `D50 addendum` headings verbatim and make parsers compatible; new decisions start at D52; pitfalls remain on-demand single file.
   - Roles/teams: 6 roles + 3 teams.
   - opencode/model: **align with OpenDIADS**; **remove `oh-my-openagent` and `superpowers` plugins**, keep only OpenDIADS' `ponytail` and `context-mode` pins; use the working `plugin` key (do not copy OpenDIADS' stale `plugins` key); commands only `audit`/`review`/`lesson`; provider restriction via OpenDIADS `policies` (drop PolyOrch-only `enabled_providers`); model/compaction aligned (`new-api/max`, keep tokens 15000, buffer 15%); remove internal gateway address from docs; existing LSP section retained and extended per the MCP ruling.
   - `status.json` / traceability: deferred (A).
   - Plan document: tracked English plan at `docs/plans/agent-governance-port/PLAN.md` (this file; replaces the git-ignored `.omo` draft).
   - Review follow-ups (2026-12-18, §5.3): strict OpenDIADS opencode values with `plugin` key; Playwright Chromium provisioning + real probe; governance pixi env at `.agents/pixi.toml`.

---

## 1. Sources, scope and evidence discipline

### 1.1 Source repositories

| Source | Path | Role | Notes |
|---|---|---|---|
| OpenDIADS current tree | `/home/ubuntu/Documents/OpenDIADS` | **primary mechanism exemplar** | Already converged a donor governance port; 33 skills, 22 rule files, 14 core agent scripts, 46 gate legs, 9 roles, 3 teams |
| OpenDIADS `.refinfo` | `/home/ubuntu/Documents/OpenDIADS/.refinfo` | **read-only donor content/mechanism library** | 26 project snapshots; 14 carry agent assets; never edit or `git add` |
| PolyOrch current tree | `/home/ubuntu/Documents/PolyOrch` | **port target** | `main` @ `d579880`; existing C0-C6, 80 rule files, 10 skills, 2 MCP entries, 3 LSP entries, `gate.sh` and test suites |
| PolyOrch snapshot under `.refinfo` | `/home/ubuntu/Documents/OpenDIADS/.refinfo/PolyOrch` | historical comparison only | read-only; not a write target |

### 1.2 Verified vs not executed

- **Verified by read-only commands during planning:** file/size counts; `OpenDIADS scripts/check.sh --list` count = 46; instruction byte sums (PolyOrch 134,079 B vs OpenDIADS 29,807 B); unique skill set across donors = 69; PolyOrch decisions have 49 `## Dn:` entries plus 6 `## D50 addendum` headings (max D51); 68 unique PIT ids; 7 C entries (C0-C6); PolyOrch working tree clean; `git log` subject-length samples.
- **Not executed in planning:** no PolyOrch/OpenDIADS full test or gate run; no MCP installation/handshake; no network verification of gateway/model availability. Execution phases must observe each new gate red before making it green (C0 negative-proof discipline).

---

## 2. OpenDIADS governance system — analysis

### 2.1 Tree and generated surface

`.agents/` is the only editable source for OpenDIADS governance:

- `.agents/AGENTS.md` — governance subtree hub; root `AGENTS.md` keeps project facts + generated regions.
- `.agents/mcp.json`, `.agents/mcp.local.json.example` — canonical MCP registry and local overlay template (`.agents/mcp.local.json` gitignored).
- `.agents/agents/targets.json` — host declarations + generation policy (opencode + project targets).
- `.agents/templates/{CONSTRAINTS,SKILL}.md`.
- `.agents/memorys/{status,conventions,decisions,pitfalls,backlog,history-archive}.md` + `.agents/memorys/decisions/D####-D####.md` + `INDEX.md`.
- `.agents/rules/common/*.md` (16), `.agents/rules/rust/*.md` (5), `.agents/rules/on-demand/edit-safety-details.md`.
- `.agents/skills/<name>/SKILL.md` (33) + `TRIGGERS.md`.
- `.agents/agents/*.md` (9 roles), `.agents/teams/*.md` (3), `.agents/shell/{entry,docs-convention,release}.md`.

Generated by `agents-cli.py sync`:
- Full files: `CONSTRAINTS.md`, `SKILL.md`, `.mcp.json`, `.opencode/opencode.json` `mcp{}` (full-object rewrite; hand-written host config outside `mcp{}` preserved).
- Regions: `AGENTS.md` `agents-skills` and `agents-memory`.
- Guard: generator exits 2 if asked to write inside `.agents/`.

### 2.2 Generator and tests (`scripts/agents/`, 14 files)

| File | Role | Key behaviour |
|---|---|---|
| `agent_common.py` | shared helpers | targets loading, deterministic JSON/text I/O, `guard_canonical`, region replacement |
| `agents-cli.py` | unified CLI | `sync` / `check` / `status` / `check --staged` (validates the staged index via `git checkout-index` in a temp tree; never rewrites worktree) |
| `hubs-links.py` | root hubs | generates `AGENTS.md` regions, `CONSTRAINTS.md` (from `check.sh --list`), `SKILL.md`; compact summaries |
| `mcp-links.py` | MCP host layer | canonical `.agents/mcp.json` -> opencode flat `mcp{}` (`enabled` key) + `.mcp.json` (`mcpServers`); `opencode_extra_mcp` allowlist; full-object rewrite removes ghost servers |
| `skills-links.py` | skill validation | name/dir match, non-empty description, strict YAML escape check, `/skill` reference resolution, every skill has exactly one owner row in `TRIGGERS.md` |
| `gate-mcp.py` | server/rule two-way lock | servers in `.agents/mcp.json` must appear in `tool-routing.md`; servers named there must exist; `tool-routing.md` must be mounted in `instructions[]` |
| `agent-lint.py` | role/team schema | role frontmatter (`name/description/mode/tools/model`), `My acceptance:` line, team members must be existing roles |
| `check-manifest.py` | manifest single-source | Cargo virtual workspace/version + pixi version; **Rust-specific, must be rewritten for PolyOrch** |
| `mcp_cli.py` | MCP lifecycle | `status`/`pins`/`setup`/`sync`/`index`; npm into project-local `.npm-prefix` (never `-g`), pixi into its env; install-state compare is idempotent; missing tool -> visible SKIP (exit 3) |
| `mcp-launch.sh` / `mcp-serve.mjs` | launcher | resolves node/pixi/local npm bin; runs npm/pixi server from the pinned registry; host-neutral |
| `serena-launch.sh` | LSP MCP launcher | `serena start-mcp-server --transport stdio --context claude-code --language-backend LSP --project <root>` |
| `mcp-servers.json` | version registry | codegraph 1.6.2, playwright 0.0.82, serena 2.1.0 |
| `test_agents.py` | behaviour tests | 14 checks: fresh-clone green, hand-edit drift -> red -> sync -> green, sync idempotence, canonical guard, MCP ghost removal, strict frontmatter, missing skill refs, staged-index read-only, second sync writes nothing |

### 2.3 MCP model

- Canonical `.agents/mcp.json`; three local servers launched by `bash scripts/agents/mcp-launch.sh <name>`; `websearch` is an opencode-only remote entry with `enabled: false` via `opencode_extra_mcp`.
- Pins and install sources live only in `scripts/agents/mcp-servers.json` (npm codegraph 1.6.2, npm playwright 0.0.82, pixi `serena` task 2.1.0).
- Two gates: `mcp-links.py` prevents host drift; `gate-mcp.py` locks server <-> `tool-routing.md` <-> instructions mount.
- `mcp_cli.py setup` is idempotent (package@version + live bin state; `--force` reinstalls); missing node/npm/pixi is a visible SKIP, never silent green.
- Donor extras (github, postgres, openspace, remote-qt-docs, memory) were dropped by OpenDIADS; PolyOrch adopts only servers with a real surface.

### 2.4 Rules, constraints and context budget

- Common rules: 16 files including `communication.md`, `tool-routing.md`, `docker.md`, `platform.md`, `constraints.md`, `edit-safety.md`; Rust pack 5; plus `on-demand/edit-safety-details.md` (32,400 B). Core `edit-safety.md` is 4,673 B resident; details are on-demand.
- `instructions[]` in `.opencode/opencode.json`: only 8 entries (`AGENTS.md`, `memorys/status.md`, `memorys/conventions.md`, `common/{constraints,security,edit-safety,tool-routing}.md`, `rust/hooks.md`) totalling 29,807 B; hard cap 65,536 B; `status.md` cap 8,000 B; `AGENTS.md` cap 16,384 B.
- Memory discipline (`common/lesson-memory.md`): five-part PIT entries (including **Forbidden**), decision D entries, append-only, `supersedes` notes instead of edits, whole-block archive exception to `<file>-archived.md`.
- Always-on five bottom-line constraints: verify immediately and stop on failure; never weaken/bypass a gate; never hand-edit a generated layer; no batch starts without explicit authorization; every conclusion carries evidence.
- Conventions (`memorys/conventions.md`): C0 executable checks observed red before trusted; C1 English artifacts with marked trigger exemptions; C2 master + exact gitlinks; C3 commit shape; C4 generated-layer discipline; C5 evidence claims name their test/command.

### 2.5 Skill and trigger model (OpenDIADS 33 skills)

- 33 skill dirs, each with `name`/`description` frontmatter.
- `TRIGGERS.md`: one intent row per owning skill plus hand-off/non-goal; `skills-links.py` enforces exactly one owning row per skill and rejects absent/dangling owners.
- OpenDIADS deliberately dropped donor-only `book-to-skill`, `ecosystem-scan`, `openspec-*`, `design-system`, `skill-creator`, `test-harness`, UI/weaknet/domain skills, etc. PolyOrch will retain its existing 10 and add the missing openspec trio from donors.
- `skills-links.py` also enforces strict YAML quoting rules and `/skill` command references (allowlist: `ponytail-audit`, `ponytail-review`, `review-hardcode`).

### 2.6 Memory archive, status and docs governance

- `status.md` 7,987 B (cap 8,000), with explicit pointer to `docs/status.json`; `decisions.md` 30,715 B active tail + 7 verbatim chunks (`D0001-D0064.md` ... `D0251-D0257.md`) + generated `INDEX.md`; `pitfalls.md` 19,345 B; on-demand `backlog.md` and `history-archive.md`.
- `scripts/context-budget-check.py` (650 lines) enforces: instructions <= 64 KiB, status <= 8,000 B, AGENTS <= 16 KiB, active decisions <= 250 KiB, chunks <= 250 KiB and <= 64 entries, contiguous IDs (D101 never minted), index freshness, split architecture + generated TOC, docs/plans caps, generated `docs/governance/CONTEXT-BUDGET.md` inventory, and negative fixtures (`tests/gates/fixtures/context-budget/cases.json`).
- `scripts/status-render.py` (644 lines) uses `docs/status.json` as present-state source and generates README / docs README / plans README / roadmap status views; validates PROVENANCE counts and status digest cap. `gate-doc-currency` and `gate-doc-recon` enforce freshness and reject stale normative copies.
- `scripts/decisions_archive.py` provides chunk/index helpers shared by context-budget and hubs-links.

### 2.7 Roles, teams, gates, hooks, CI

- Roles (9): `agent-infra`, `build-ci`, `code-reviewer`, `deploy-ops` (deferred), `evidence-critic`, `release-captain`, `rust-core`, `studio-frontend` (deferred), `toolchain-compiler`; teams (3): `agent-infrastructure`, `delivery-review`, `routing`. Role admission rule: one role exists only if it owns one acceptance command nobody else can sign; derive by artifact surface, not title; merge surfaces whose acceptance substitutes; derived count is the cap.
- `scripts/check.sh` (336 lines): 46 legs, `--list` single census; `lib/gate-protocol.sh` + `lib/gate-runner.sh` implement tri-state: each leg writes a structured result file; parent trusts only that file, validates exit-code/status agreement, fails closed on missing/malformed/duplicate/unknown/zero-test; `--strict` turns required skips into fail; optional whitelist currently empty; writes `results.tsv`, `summary.txt`, per-leg logs.
- `gate-selftest.sh` (245 lines) negative-proves the protocol, including stdout forgery, zero-test leg, strict subset refusal, CI supply-chain pins.
- Hooks: `pre-commit` runs `agents-cli.py check --staged`; `commit-msg` runs `check-commit-shape.sh`; `install-hooks.sh` copies into `.git/hooks` (never hooksPath).
- CI: pinned-action-SHA workflow, sha256-verified pinned pixi, `CI=1` + `bash scripts/check.sh --strict`, artifact upload; a nightly heavy workflow exists.
- Product-specific gates to reject for PolyOrch: `gate-gjb-subset`, `gate-rte-version`, `gate-lockstep`, `gate-contract-sync`, `gate-verification-baseline`, `gate-scheduling-contract`, `gate-data-handling`, `gate-provenance`, `gate-traceability`, `gate-p1-*`/`gate-p2-*`, `gate-plant`, Cargo manifest logic, full `status-render`/status/traceability stack (deferred). The OpenDIADS front-door contract is adapted to `polyorch.sh` as `scripts/check-entry.sh` (user direction 2026-12-18).

---

## 3. `.refinfo` donor library — analysis

### 3.1 Governance asset matrix (excluding node_modules/build caches)

`V` in the tables below abbreviates the read-only multi-host donor snapshot; its project name is withheld per C6.

| Project | Skills | Rule files | Memory files | Roles/Teams | `scripts/agents` files | MCP config | Reusable / anti-pattern |
|---|---:|---:|---:|---|---:|---|---|
| MediaServo | 39 | 85 | 5 | 10 / 5 | 44 | `.agents/mcp.json` | Richest content (roles/teams/rules/tests); monolithic 1157-line `cli.py`, product/media coupling, identity guard — do not copy wholesale |
| ModuKit | 43 | 83 | 6 | 0 / 0 | 20 | `.agents/mcp.json`, `.mcp.json` | Best structure: modular generators, multi-host targets, full MCP rewrite, `skill-lint`, `rule-ref-lint`, `memory-aggregate`, `constraints-index`, `mcp-cli`, `mcp-file-guard`, check registry, re-staging hooks |
| Multi-host donor V | 39 | 41 | 4 | 0 / 0 | 0 (flat scripts) | `.agents/mcp.json`, `.mcp.json` | Multi-host targets (codebuddy/trae/qoder/claude/cursor/opencode), large `skills-links`/`rules-links`, `mcp-cli`, `mcp-file-guard`, `.serena/project.yml`, extra MCP servers (postgres/openspace/serena/playwright) — read-only evidence, name not repeated in formal docs per C6 |
| AUDESYS / weftik | 22 / 25 | 17 / 17 | 4 / 4 | 0 / 0 | 0 | embedded in opencode | `ref-*` domain skills, full `openspec-*` set, `design-system`, `test-harness`, `skill-creator`, `archify`; `decision-gates.md`/`git-workflow.md`/`skill-guide.md` include Chinese/NocoBase legacy — translate/sanitize or reject |
| OmniLet | 23 | 81 | 5 | 0 / 0 | 0 | embedded | 13 language packs; `repo-audit`, `openspec-*`, `test-harness`, `review-hardcode`; no generator scripts |
| CxxKit | 6 | 18 | 4 | 0 / 0 | 0 | none under `.agents` (embedded opencode) | Closest C++/CMake project: `paths:` rule frontmatter, check.sh clang-format/naming/C++11/sanitizers/coverage; reference `clangd` LSP and frontmatter shape |
| ms_rtc | 0 | 0 | 9 | 1 / 0 | 0 | none | Release-shell pattern: `.agents/shell/*`, targets.json, commit/changeid lint, submodule pinner; applies only if PolyOrch is a release shell (it is not) |
| PolyOrch snapshot | 10 | 80 | 4 | 0 / 0 | 0 | none | Current target's historical snapshot; lacks governance infrastructure |
| OpenCTK | 0 | 0 | 3 | 0 / 0 | 0 | none | Memory seed only; no mechanism |
| dora / openplc-* / others | — | — | — | — | — | — | External project rules (`.claude`, `CLAUDE.md`, CI workflows); not governance templates; no product content to port |

### 3.2 Complete unique skill set (69 skills) and disposition

| Skill | Source projects | Disposition / note |
|---|---|---|
| `adjudication-walkthrough` | MediaServo/ModuKit/OmniLet/OpenDIADS/PolyOrch/V | Keep; rebase to OpenDIADS updated version (queue discipline/closure/evidence) |
| `ai-slop-cleanup` | ModuKit/V | Add (adapt) — generic code/doc noise cleanup |
| `api-interface-design` | MediaServo/ModuKit/OmniLet/OpenDIADS/V | Add (adapt to PolyOrch CMake helper API contracts) |
| `archify` | weftik | Optional/defer — standalone HTML diagram tool |
| `ast-grep-rewrites` | ModuKit/V | Optional/defer — tool dependency, CMake/shell repo |
| `book-to-skill` | AUDESYS/CxxKit/MediaServo/ModuKit/OmniLet/PolyOrch/V/weftik | Keep — vendored package; preserve provenance/attribution |
| `brainstorming` | OpenDIADS | Add (adapt; local copy now needed because superpowers plugin is removed) |
| `branch-isolation-and-closeout` | MediaServo | Optional or merge — worktree isolation/closeout |
| `browser-testing` | MediaServo/ModuKit/OmniLet/V | Add (adapt; remove media/SFU text; align with Playwright MCP) |
| `ci-cd-automation` | MediaServo/ModuKit/OmniLet/V | Add (adapt to PolyOrch check.sh/CI) |
| `code-review-and-quality` | MediaServo/ModuKit/OpenDIADS/V | Add (adapt OpenDIADS version) |
| `code-simplification` | MediaServo/ModuKit/OmniLet/OpenDIADS/V | Add |
| `constraint-driven-development` | ModuKit/V | Add (adapt) |
| `context-engineering` | MediaServo/ModuKit/OmniLet/OpenDIADS/V | Add (adapt to PolyOrch rules/context budget) |
| `debugging-and-error-recovery` | MediaServo/ModuKit/OpenDIADS/V | Add |
| `decision-lenses` | OpenDIADS | Add |
| `deprecation-and-migration` | MediaServo/ModuKit/OpenDIADS/V | Add |
| `design-library` | MediaServo | Reject — 3.7 MB UI data, no frontend product surface |
| `design-system` | AUDESYS/MediaServo/weftik | Reject — donor UI tokens/design system |
| `doc-audit` | AUDESYS/CxxKit/MediaServo/ModuKit/OmniLet/OpenDIADS/PolyOrch/V/weftik | Keep; rebase to OpenDIADS newer version, adapt to PolyOrch docs layout |
| `documentation-and-adrs` | MediaServo/ModuKit/OpenDIADS/V | Add (adapt to `docs/architecture.md` + memory decisions) |
| `ecosystem-scan` | AUDESYS/CxxKit/ModuKit/OmniLet/PolyOrch/weftik | Keep; existing `SKILL.md` registry row currently points to `repo-audit` instead of this directory (lint will catch) |
| `executing-plans` | OpenDIADS | Add (adapt; replaces superpowers plugin workflow) |
| `expert-panel-review` | MediaServo/ModuKit/OpenDIADS | Add |
| `incremental-implementation` | MediaServo/ModuKit/OmniLet/OpenDIADS/V | Add |
| `lesson-review` | many | Keep; rebase to OpenDIADS updated version |
| `lsp-code-analysis` | MediaServo/ModuKit/V | Reject as separate skill; absorb into `tool-routing.md` |
| `mechanism-porting` | MediaServo/OpenDIADS | Add |
| `observability-and-instrumentation` | MediaServo/ModuKit/OpenDIADS/V | Defer/adapt — OpenDIADS version targets its kernel observatory ring; no equivalent PolyOrch runtime surface yet |
| `openspec-apply` | AUDESYS/weftik | Reject duplicate alias; keep PolyOrch's `-change` named skill |
| `openspec-apply-change` | ModuKit/OmniLet/PolyOrch/V | Keep |
| `openspec-archive` | AUDESYS/weftik | Reject duplicate alias |
| `openspec-archive-change` | ModuKit/OmniLet/PolyOrch/V | Keep |
| `openspec-explore` | AUDESYS/MediaServo/ModuKit/OmniLet/V/weftik | Add — fills existing PolyOrch openspec gap (e.g. `.refinfo/ModuKit/.agents/skills/openspec-explore/SKILL.md`) |
| `openspec-propose` | AUDESYS/MediaServo/ModuKit/OmniLet/V/weftik | Add — fills gap (e.g. `.refinfo/ModuKit/.agents/skills/openspec-propose/SKILL.md`) |
| `openspec-sync-specs` | AUDESYS/ModuKit/OmniLet/PolyOrch/V/weftik | Keep |
| `openspec-verify` | AUDESYS/weftik | Add — fills gap (e.g. `.refinfo/AUDESYS/.agents/skills/openspec-verify/SKILL.md`) |
| `parallel-subagent-delivery` | MediaServo/OpenDIADS | Add |
| `performance-optimization` | MediaServo/ModuKit/OmniLet/V | Defer/adapt — donor content heavily bound to media/engine; revisit when a measurable performance surface exists |
| `plan-brief` | MediaServo/OpenDIADS | Add |
| `planning-and-task-breakdown` | ModuKit/V | Reject duplicate — `writing-plans` covers it |
| `ref-beckhoff` | AUDESYS/weftik | Reject — industrial automation domain |
| `ref-codesys` | AUDESYS/weftik | Reject |
| `ref-fuxa` | AUDESYS/weftik | Reject |
| `ref-ignition` | AUDESYS/weftik | Reject |
| `ref-intouch` | AUDESYS/weftik | Reject |
| `ref-labview` | AUDESYS/weftik | Reject |
| `ref-qtouch` | AUDESYS/weftik | Reject |
| `repo-audit` | MediaServo/ModuKit/OpenDIADS/V | Add/adapt — registry row already exists in `SKILL.md:31` but directory is missing; fix directory/row pairing |
| `repo-triage` | MediaServo/ModuKit/OpenDIADS/V | Add (adapt layers to cmake/tests/examples/docs/scripts/.agents) |
| `reuse-first` | MediaServo/OpenDIADS | Add (adapt; aligns with PolyOrch `docs/governance/reuse-first-supplier.md`) |
| `review-hardcode` | ModuKit/OmniLet/V | Reject duplicate — merged into `security-hardening` |
| `rust-engineering` | ModuKit/OpenDIADS/V | Add (adapt commands to PolyOrch Rust face/examples) |
| `rust-patterns` | ModuKit/OpenDIADS/weftik | Add (adapt; verify provenance/attribution) |
| `rust-testing` | ModuKit/OpenDIADS/weftik | Add (adapt; verify provenance/attribution) |
| `security-hardening` | MediaServo/ModuKit/OmniLet/OpenDIADS/V | Add (adapt) |
| `shipping-and-launch` | MediaServo/ModuKit/OpenDIADS/V | Add (adapt to PolyOrch version/release surface) |
| `skill-authoring` | ModuKit/OpenDIADS | Add (preferred over `skill-creator`) |
| `skill-creator` | AUDESYS/V/weftik | Reject duplicate or fold features into `skill-authoring` |
| `skill-router` | many | Keep; rebase to OpenDIADS newer version |
| `source-driven-development` | MediaServo/ModuKit/OmniLet/OpenDIADS/V | Add |
| `subagent-orchestration` | ModuKit/V | Reject duplicate — `parallel-subagent-delivery` covers it |
| `test-driven-development` | MediaServo/ModuKit/OpenDIADS/V | Add (adapt to `cmake -P`/`tests/run.sh`/CTest; no cargo commands) |
| `test-harness` | AUDESYS/MediaServo/ModuKit/OmniLet/V/weftik | Defer/optional — PolyOrch has its own test harness |
| `think-before-act` | many | Keep; rebase to OpenDIADS updated version |
| `ui-conformance` | MediaServo | Reject — no UI product surface |
| `ui-ux-review` | MediaServo | Reject |
| `weaknet-testing` | MediaServo | Reject — media/weak-network specific |
| `writing-plans` | OpenDIADS | Add (adapt; local copy since superpowers plugin is removed) |

**Summary:** Adjudication 1 = A — adopt the full adapted set: OpenDIADS 33 as skeleton, keep PolyOrch's existing 10, add donor `openspec` gaps and generic increments; reject domain skills; optional/deferred items listed above.

### 3.3 Shared skeleton and donor differences

- Five common layers: single source `.agents/` -> generated host layers -> generator + gates -> append-only/archive memory -> execution confirmation gate.
- Structure: ModuKit and multi-host donor V's modular generators/multi-host targets beat MediaServo's monolith; OpenDIADS' converged 14-script/two-target/strict-gate form is the direct base for PolyOrch; MediaServo's extra lints/tests (promises, quotas, generated-tracked, rule-ref-lint, mcp_probe, deeper agent_lint) fill gaps in OpenDIADS.
- Content: OpenDIADS 33 skills + 16 common + 5 rust + on-demand split is the cleanest base; donor extras are selectively useful (`openspec-explore/propose/verify`, `ai-slop-cleanup`, `expert-panel-review`, `constraint-driven-development`, `reuse-first`, etc.).
- Anti-patterns not to import: monolithic `cli.py`, product/media text, identity guards, user/home absolute paths, Chinese config comments/NocoBase legacy, internal gateway IPs, `.refinfo` as project content, donor numbering used as local IDs.

---

## 4. PolyOrch baseline and gaps

### 4.1 Measured metrics

| Metric | PolyOrch now | OpenDIADS | Action |
|---|---|---|---|
| `.opencode/opencode.json` `instructions[]` total | **134,079 B** (16 entries) | 29,807 B (8 entries, cap 65,536) | Split/slim + budget gate |
| `AGENTS.md` | 8,834 B (no generated regions) | 7,586 B (2 generated regions) | Add `agents-skills`/`agents-memory`; cap 16 KiB |
| `status.md` | **57,633 B** | 7,987 B | Split to <8 KB digest + history archive/decision chunks |
| `edit-safety.md` | **30,828 B** single resident file | 4,673 B core + 32,400 B on-demand | Split core + on-demand detail |
| Memory files | 4 (status/conventions/decisions/pitfalls; total 287,005 B) | 6 + decision chunks (14 files) | Add backlog/history-archive/decision chunks + INDEX; append-only/archive rules |
| D / PIT / C ids | 49 `## Dn:` + 6 `## D50 addendum`; 68 PIT; C0-C6 | D1-D257 chunked; C0-C5 | Parser compatibility for addenda; new decisions from D52 |
| Skills | 10 dirs | 33 | Full adapted set (Adjudication 1 = A); `TRIGGERS.md` |
| `SKILL.md` registry | hand-authored; `repo-audit` row references absent directory (actual dir `ecosystem-scan`) | Generated from template + dirs | Generate; lint catches drift |
| Rules | 80 files: common 12 + 13 language packs (rust/cpp/... 5 each + web 7) [+ README] | 22: common 16 + rust 5 + on-demand 1 | Add missing common files; sync updated content; split edit-safety |
| Generator/gates | No `scripts/agents/`; `gate.sh` embeds C1-C6 + offline suite; `gate-gen.py`/`ctest.sh`/pixi scripts | 14 agent scripts + 46-leg `check.sh` + gate lib/protocol | Build full agent-governance script layer; keep `gate.sh` as legacy leg |
| MCP | opencode has 2 entries: websearch disabled + local-codegraph via node wrapper; no canonical registry/`.mcp.json`/lifecycle | 3 local + websearch allowlist; generated + gated + lifecycle | Adjudication 2 = B: all enabled + clangd/CMake LSP; `.agents/pixi.toml` env for serena |
| LSP | rust-analyzer / bash-language-server / remark-language-server via `init-lsp-wrap.mjs` | no opencode lsp (uses serena) | Retain existing + add clangd and CMake language server (per MCP ruling) |
| Roles/teams | none | 9 roles / 3 teams + agent-lint | 6 derived roles + 3 teams (Adjudication 5 = A) |
| Hooks/CI | no `.github/`; no hooks | pre-commit/commit-msg/install-hooks; strict CI + nightly | Build; adapt CI to PolyOrch toolchain |
| Docs governance | docs README/architecture/derived/modules/reference/governance; C2/C3; no CONTEXT-BUDGET, no link/promise/scripts lint | context-budget, doc-currency, doc-recon, promises, links | Add context-budget + links/promises/scripts lint/doc-recon; defer status.json/traceability (Adjudication 7 = A) |

### 4.2 Existing conventions/rules observations

- `conventions.md` has C0-C6; C1-C6 checks are embedded into `scripts/gate.sh` by `gate-gen.py`; C4 allows `README_zh.md`, `.omo/`, trigger phrases and canonical Chinese brand string; C5 locks `docs/reference/xmake-skills/`; C6 forbids naming the sibling project in formal docs. **Keep existing numbering/semantics; do not overwrite with OpenDIADS numbers.** Add C7 (generated-layer sync) and C8 (resident context budget) as needed.
- `.agents/rules/common/constraints.md` is currently 533 B of Cargo.lock text, mostly irrelevant to PolyOrch (CMake helper surface, no root Cargo workspace); replace with the five bottom-line constraints plus PolyOrch-specific constraints, each with an executable check.
- `testing.md` mentions 80% coverage and cargo test, mismatched with `tests/run.sh` (`cmake -P` cases) and `scripts/ctest.sh`; rewrite with OpenDIADS metric-integrity/zero-count-positive-control ideas using PolyOrch commands.
- `agents.md` lists external `~/.claude/agents/` roster, no role admission/execution gate; adopt OpenDIADS rewrite and point to `.agents/agents/`.
- `edit-safety.md` holds valuable PolyOrch PIT lessons (30 KB); keep their content but split into resident core + on-demand details.
- `decisions.md` repeats `D50 addendum`; `check-numbering.sh` (matches `^## D[0-9]+`) would false-positive duplicates and `decisions_archive.py` (`^## D(\d+):`) misses addenda. Adjudication 4 = A: preserve headings verbatim and adapt parsers; do not rewrite history; new decisions start D52.
- `SKILL.md` registry mismatch (`repo-audit` row vs `ecosystem-scan` dir) is a live drift example.
- `docs/architecture.md` is 21,807 B (under cap); no split needed; adapt chunk/architecture map checks to allow no split architecture dir if unnecessary.

### 4.3 Risks found in analysis

1. Resident context budget already exceeded (highest priority).
2. `SKILL.md`/skill directory mismatch.
3. `scripts/gate.sh` exits without a structured result file; direct integration into tri-state runner would fail unless wrapped by an explicit adapter (`gate_ok`/`gate_fail` based on exit code).
4. PolyOrch C4 scan scope/exemptions differ from OpenDIADS `gate-i18n.sh` (roots include scripts/.opencode; trigger markers); must adapt to avoid false red on README_zh/canonical strings/trigger phrases.
5. `.opencode/init-mcp-openspace.mjs` is unreferenced legacy; retire after verification.
6. Donor skills/configs may contain Chinese, internal IPs, product terms; sanitize and security-review before landing (C4/C6).
7. New gate fixtures must not go under `tests/cases/t-*.cmake` (GLOB picks them up as product tests); put under `tests/gates/` or `scripts/agents/fixtures/`.

---

## 5. Adjudication record

### 5.1 User-adjudicated one by one (2026-12-18)

| # | Topic | Ruling | Key note |
|---|---|---|---|
| 1 | Skill coverage | **A** | Full adapted set — OpenDIADS 33 skeleton + existing PolyOrch 10 + donor openspec gaps + generic increments; reject domain skills; optional/defer items listed in §3.2 |
| 2 | MCP enablement/install | **B** | All enabled: codegraph, playwright, serena + clangd/CMake LSP; governance env at `.agents/pixi.toml` (explicit manifest path; no root `pixi.toml`); Playwright Chromium install + real navigation probe; project-local npm prefix; no global installs |
| 3 | Commit shape | **A** | Adopt OpenDIADS rule for new commits only: `commit-msg` hook + CI range check; existing history untouched; types `feat|fix|refactor|docs|test|chore|perf|ci`; <=72 chars subject/body lines, no trailing period |
| 4 | Memory migration | **A** | Full archive migration; keep `D50 addendum` headings verbatim + parser/numbering compatibility; status <8 KB + history-archive/backlog; decisions active tail + verbatim chunks (<=64 entries/<=250 KiB) + INDEX; pitfalls remains on-demand single file; new decisions start D52 |
| 5 | Roles/teams | **A** | 6 roles (`agent-infra`, `code-reviewer`, `evidence-critic`, `build-ci`, `cmake-surface`, `release-captain`) + 3 teams (`agent-infrastructure`, `delivery-review`, `routing`) |
| 6 | opencode/model config | **A + amendment** | Align with OpenDIADS; **remove `oh-my-openagent` and `superpowers` plugins**; keep only OpenDIADS' `@dietrichgebert/ponytail@5.3.3` and `context-mode@2.2.4`; policies/permissions/watcher/skills/references aligned; `default_agent: build`; commands only `audit`/`review`/`lesson`; use the working `plugin` key (OpenDIADS' `plugins` key is treated as stale); drop duplicate `enabled_providers` and enforce provider restriction via `policies`; model/compaction aligned to OpenDIADS (`new-api/max`, keep tokens 15000/buffer 15%); clean internal gateway address from docs; retain existing LSP and extend per Adjudication 2 |
| 7 | `status.json` / traceability | **A** | Deferred — do not port `status.json`, `status-render.py`, traceability ledger/checks now; trigger to revisit when machine-readable present-state/status views are needed; do port context-budget, memory-digest, links/promises/doc-recon adapted |
| 8 | Plan location | **B** | Move plan to tracked English `docs/plans/agent-governance-port/PLAN.md` (this file), update `docs/README.md`; remove git-ignored `.omo` draft |

### 5.2 Standing rulings (from analysis, not re-walked; any can be challenged)

| ID | Ruling | Source evidence | Phase |
|---|---|---|---|
| N1 | `.agents/` single source; all host layers generated (`AGENTS.md` regions, `CONSTRAINTS.md`, `SKILL.md`, `.mcp.json`, opencode `mcp{}`) | OpenDIADS targets/generators, archived port plan | P1 |
| N2 | Modular generator shape (agent_common + agents-cli + links scripts), not MediaServo monolithic `cli.py` | OpenDIADS `scripts/agents/`; MediaServo `cli.py:7` | P1 |
| N3 | Canonical `.agents/mcp.json` + pinned `mcp-servers.json` + full-object rewrite + `opencode_extra_mcp` allowlist (`websearch` disabled) | OpenDIADS `mcp-links.py`, `targets.json` | P1 |
| N4 | MCP server set: all three local servers enabled (`local-codegraph`, `local-playwright`, `local-serena`) + clangd / CMake LSP; governance env at `.agents/pixi.toml`; Playwright Chromium provisioning + real navigation probe | Adjudication 2 = B; review adjudications R2/R3 | P1 |
| N5 | MCP lifecycle CLI (`status/pins/setup/sync/index`, idempotent, SKIP 3 when tool absent), launcher, optional `mcp_probe` handshake; project-local npm prefix, no global install | OpenDIADS `mcp_cli.py`/launcher; MediaServo `mcp_probe.py` | P1/P2 |
| N6 | Context budgets: instructions <=64 KiB, status <8,000 B, AGENTS <=16 KiB; edit-safety core + on-demand split; negative fixtures; must observe red->green | OpenDIADS `context-budget-check.py:38-47`, `docs/governance/CONTEXT-BUDGET.md`; PolyOrch measured sizes | P1 |
| N7 | Memory model: status digest/conventions/decisions active tail + chunks + INDEX/pitfalls/backlog/history-archive; append-only + supersedes + whole-block archive exception; D50 addendum compatible parsers | OpenDIADS memory rules; PolyOrch 49 D + 6 addenda | P1 |
| N8 | `status.json` / status-render / traceability ledger deferred; only context-budget/memory-digest/links/promises/doc-recon now | OpenDIADS `status-render.py`, `traceability-check.py`; Adjudication 7 | P3/DEFER |
| N9 | Rules common adapt/add: `communication.md`, `tool-routing.md` (rewrite for PolyOrch servers/LSP), `docker.md` (generic only; remove media/RTC/ICE/STUN text), `constraints.md` (five bottom-line + PolyOrch constraints; remove Cargo-specific), `agents.md` (role admission/execution gate), `lesson-memory.md` (new supersedes/archive/Forbidden), `testing.md` (metric integrity/positive control, PolyOrch commands), `development-workflow.md` (weakest-executor/reconcile/bounded send-back/ignore locality), `edit-safety.md` (core + on-demand); audit/sync other common rules; defer/reject `platform.md` | OpenDIADS common rules; PolyOrch existing common 12 | P1/P3 |
| N10 | Language packs: keep 13 dirs on disk; mount core only; sync Rust pack files from OpenDIADS/donors and adapt commands; no fabricated CMake rule pack as a port (future self-authored item if needed) | OpenDIADS rust pack; PolyOrch language packs; CxxKit `paths:` reference | P3 |
| N12 | Skills validation: `TRIGGERS.md` one owner per intent; `skills-links.py` strict frontmatter/YAML/slash refs; merge MediaServo/ModuKit checks (description <=1024, SKILL.md <=800 lines, `@path` refs resolve, registry mention); fix `repo-audit` row | OpenDIADS `skills-links.py`; MediaServo/ModuKit `skill-lint.py`; PolyOrch `SKILL.md:31` | P1/P3 |
| N13 | Roles/teams: derive 6 roles + 3 teams (Adjudication 5 = A); `agent-lint` with MediaServo-depth checks; no empty/deferred roles for absent crates/Studio/deploy | OpenDIADS roles/teams; MediaServo `agent_lint.py`; PolyOrch surfaces | P3 |
| N14 | Hooks/CI: `pre-commit` `agents-cli check --staged`; `commit-msg` commit-shape; `install-hooks.sh` copy to `.git/hooks`; `.github/workflows/ci.yml` strict mirror with pinned action SHAs and artifacts; no root `pixi.toml` for generic gates; serena uses the `.agents/pixi.toml` env explicitly | OpenDIADS hooks/CI; Adjudication 3 | P2 |
| N15 | Gate registry: port `check.sh` + tri-state `gate-protocol.sh`/`gate-runner.sh` + `gate-selftest.sh`; keep `scripts/gate.sh` as legacy leg wrapped with explicit tri-state adapter; later optionally split C1-C6 | OpenDIADS check library; PolyOrch `gate.sh` | P2 |
| N16 | Generic gates: `gate-i18n` (+self-test, C4-adapted), `skill-lint`, `gate-agents` (`agents-cli check` + `agent-lint` + `test_agents`), `gate-mcp`, `numbering` (addendum-compatible), `commit-shape`, `context-budget`, `memory-digest`, `doc-links` (replaces C3 inline check, self-tested), `check-promises`, `scripts-lint`, `check-generated-tracked`, `manifest` (PolyOrch CMake version), `rule-ref-lint` (allowlist external historical PIT refs), `doc-recon` (PolyOrch stale claims), `gate-selftest` | OpenDIADS/gates; MediaServo/ModuKit lints | P1/P2 |
| N17 | Reject OpenDIADS product gates: GJB/RTE/lockstep/provenance/traceability/contract-sync/verification-baseline/scheduling-contract/data-handling/p1-p2/plant/Cargo manifest/full status-render; front-door contract adapted to `polyorch.sh` as `scripts/check-entry.sh` | OpenDIADS product-specific scripts; user direction 2026-12-18 | REJECT/ADAPT |
| N18 | Donor scripts: adopt/adapt `check_generated_tracked.py`, `check_promises.py`, `scripts_lint.py`, `agent_lint.py` (depth), optional `mcp_probe.py`, `mcp-file-guard.py`, `rule_ref_lint.py`, lightweight `check_quotas.py`; reject/merge `cli.py`, `memory-aggregate`/`skills-index`/`constraints-index` (covered by hubs-links), multi-host links scripts (two targets for now), `check_memory_ownership`/`check_no_parent` (C6 covers; submodule-specific), `verify-codebuddy-host`, full `rules_lint`; merge docs-numbers into numbering | MediaServo/ModuKit donor scripts | P2/P3 |
| N19 | opencode/config: `mcp{}` generated; hand-written config aligned with OpenDIADS (policies/permissions/watcher/skills/references; commands only `audit`/`review`/`lesson`; `plugin` key singular; provider restriction via `policies`, drop duplicate `enabled_providers`); plugins only ponytail + context-mode (Adjudication 6 amendment); model/compaction aligned; LSP retained/extended; sanitize `agent-model-tiers.md` internal IP; defer `oh-my-openagent.jsonc`; clean unused wrappers | OpenDIADS opencode config; donor model config; PolyOrch `.opencode` | P2/P3 |
| N20 | Git hygiene: add `.gitattributes`; update `.gitignore` for `.agents/mcp.local.json`, `.agents/tmp/`, `scripts/agents/.npm-prefix/`, `/.opencode/agents/`; generated files tracked and checked; keep existing `.refinfo`/`.omo/*` ignore | OpenDIADS gitignore/gitattributes; MediaServo generated-tracked | P1/P2 |
| N21 | Preserve PolyOrch C0-C6 numbering; add C7 generated-layer sync, C8 resident context budget, etc. as needed with executable checks observed red | PolyOrch conventions; OpenDIADS conventions | P1/P2 |
| N22 | Ported assets compliance/sanitization: all English (C4); trigger markers consistent with gate-i18n; strip donor domain/product names and internal IPs; preserve provenance/attribution (book-to-skill, rust skills); localize numbering references | PolyOrch C4/C5/C6; donor licenses/anchors | P3/P4 |
| N23 | Execution discipline: no execution without user confirmation; phased small steps; baseline compare; rollback per phase; no auto commit/push | PolyOrch Execution Gate; OpenDIADS plan | all |

### 5.3 Review follow-up adjudications (2026-12-18)

User-adjudicated one by one after the plan review:

| # | Topic | Ruling | Key note |
|---|---|---|---|
| R1 | OpenCode config alignment | **A** | Strict OpenDIADS values: commands `audit`/`review`/`lesson`; plugin key `plugin` (singular; OpenDIADS' `plugins` treated as stale); plugins only ponytail + context-mode; provider restriction via `policies`, drop duplicate `enabled_providers`; model/compaction aligned |
| R2 | Playwright browser provisioning/probe | **A** | `mcp_cli.py setup` installs Chromium for the pinned Playwright package; status checks browser presence; a real JSON-RPC probe navigates `about:blank`; missing browser = visible SKIP (exit 3), strict fail |
| R3 | Governance pixi manifest location | **A** | Use `.agents/pixi.toml` (+ `.agents/pixi.lock`) and explicit `--manifest-path`; no root `pixi.toml`; product manifest search and `scripts/pixi-init.sh` behavior stay unchanged |

---

## 6. Target architecture and file map

### 6.1 Target tree (NEW / CHANGE / KEEP / RETIRE)

```text
PolyOrch/
├── AGENTS.md                         [CHANGE] keep narrative; add generated regions
│                                     <!-- BEGIN:agents-skills --> ... <!-- END:agents-skills -->
│                                     <!-- BEGIN:agents-memory --> ... <!-- END:agents-memory -->
├── SKILL.md                          [CHANGE] generated from template + .agents/skills (keep plugin/static narrative in template)
├── CONSTRAINTS.md                    [NEW]    generated from template + scripts/check.sh --list
├── .mcp.json                         [NEW]    generated from .agents/mcp.json
├── .gitattributes                    [NEW]    OpenDIADS-style line ending/binary policy
├── .gitignore                        [CHANGE] add local MCP overlay/npm-prefix/agents generated dirs/tmp
├── .opencode/
│   ├── opencode.json                 [CHANGE] aligned with OpenDIADS values; mcp{} generated; policies/permissions/watcher/skills/references; commands audit/review/lesson; plugin key plugin; only ponytail + context-mode; model/compaction aligned; LSP retained + clangd/CMake
│   ├── init-lsp-wrap.mjs             [KEEP]   used by existing/extended LSP entries
│   ├── init-mcp-codegraph.mjs        [RETIRE after verification] replaced by mcp-launch registry
│   ├── init-mcp-openspace.mjs        [RETIRE after verification] unused legacy
│   └── agent-model-tiers.md          [CHANGE] sanitize internal IP; align to actual OpenDIADS-aligned config (no donor internal address)
├── .agents/
│   ├── pixi.toml / pixi.lock         [NEW]    governance env for serena (explicit --manifest-path; no root pixi.toml)
│   ├── AGENTS.md                     [NEW]    governance subtree hub
│   ├── mcp.json                      [NEW]    canonical mcpServers: local-codegraph, local-playwright, local-serena
│   ├── mcp.local.json.example        [NEW]
│   ├── agents/targets.json           [NEW]    opencode + project targets; generated_tracked/forbidden_paths
│   ├── agents/*.md                   [NEW]    6 roles
│   ├── teams/*.md                    [NEW]    3 teams (agent-infrastructure, delivery-review, routing)
│   ├── templates/{SKILL.md,CONSTRAINTS.md} [NEW]
│   ├── memorys/
│   │   ├── status.md                 [CHANGE] resident digest <8,000 B; detail to archive/decisions chunks
│   │   ├── conventions.md            [CHANGE] keep C0-C6; add C7/C8 with checks
│   │   ├── decisions.md              [CHANGE] active tail; D50 addenda preserved; new D52+
│   │   ├── decisions/D####-D####.md + INDEX.md [NEW] verbatim chunks + generated index
│   │   ├── pitfalls.md               [KEEP/CHANGE] 68 entries; on-demand single file
│   │   ├── backlog.md                [NEW]
│   │   └── history-archive.md        [NEW]
│   ├── rules/
│   │   ├── common/                   [CHANGE] sync/add communication, tool-routing, docker(sanitized), constraints(rewrite), agents(admission/gate), lesson-memory, testing, development-workflow, edit-safety(core); audit others
│   │   ├── on-demand/edit-safety-details.md [NEW] merge PolyOrch + OpenDIADS details
│   │   └── {cpp,rust,python,typescript,web,...}/ [KEEP/CHANGE] 13 packs; sync Rust pack; no fabricated CMake pack (deferred)
│   ├── skills/<existing 10 + ported set> [CHANGE/NEW] full adapted set per §3.2; TRIGGERS.md [NEW]
│   └── shell/                        [DEFER/optional]
├── scripts/
│   ├── agents/                       [NEW/ADAPT] core generators, MCP lifecycle/launchers, agent-lint, check-manifest (CMake), test_agents, mcp_probe, skill/rule refs lints as needed
│   ├── hooks/{pre-commit,commit-msg} + scripts/install-hooks.sh [NEW]
│   ├── lib/{gate-protocol.sh,gate-runner.sh} [NEW]
│   ├── check.sh                      [NEW] tri-state registry (--list/--strict/report)
│   ├── gate-i18n.sh                  [NEW/ADAPT]
│   ├── check-numbering.sh            [NEW/ADAPT]
│   ├── gate-context-budget.sh + context-budget-check.py + decisions_archive.py [NEW/ADAPT] + fixtures (isolated dir)
│   ├── gate-memory-digest.sh, gate-ruling-evidence.sh, gate-doc-recon.sh, check-commit-shape.sh, gate-selftest.sh [NEW/ADAPT]
│   ├── check-promises.py, scripts_lint.py, check_generated_tracked.py, rule-ref-lint.py, check-docs-links.py [NEW/ADAPT]
│   ├── gate.sh + gate-gen.py         [KEEP] C1-C6 + offline suite; legacy leg wrapped by check.sh
│   ├── ctest.sh                      [KEEP]
│   └── pixi* helpers                 [KEEP]
├── docs/
│   ├── CONTEXT-BUDGET.md             [NEW] generated inventory + budget report
│   ├── README.md                     [CHANGE] add plan row / plans directory note
│   └── plans/agent-governance-port/PLAN.md [NEW] this tracked plan
├── .github/workflows/ci.yml          [NEW] strict mirror + artifacts (no product toolchain assumptions)
└── tests/gates/ or scripts/agents/fixtures/ [NEW] negative fixtures (outside tests/cases/t-*.cmake glob)
```

### 6.2 Planned `instructions[]` mount (post-P1, target <=64 KiB)

1. `AGENTS.md` (with generated regions, <=16 KiB)
2. `.agents/memorys/status.md` (<8 KiB)
3. `.agents/memorys/conventions.md` (C0-C6 + new C7/C8; current 12.6 KiB)
4. `.agents/rules/common/constraints.md`
5. `.agents/rules/common/security.md`
6. `.agents/rules/common/edit-safety.md` (slim core)
7. `.agents/rules/common/tool-routing.md`
8. `.agents/rules/common/communication.md` (small; optional if budget tight)
9. `.agents/rules/rust/hooks.md` (or the hooks file appropriate to PolyOrch)
- Not mounted: `decisions.md`, `pitfalls.md`, `backlog.md`, `history-archive.md`, `rules/on-demand/*`, other language packs.

---

## 7. Phased execution plan

> Each phase ends with verification; any failure stops, re-reads, restores; never stack fixes on an unverified failure. No execution before explicit user confirmation. Baseline must be captured first because environment-dependent skips/failures may exist.

### P1 — Foundation: memory/budget, single source, generator, MCP, rule mount

**P1-1 Baseline capture (read-only)**
- Record `git rev-parse HEAD`, `git status --short`, current instruction byte sums, and baseline output of `bash tests/run.sh` / `bash scripts/gate.sh` (if approved).
- Acceptance: baseline recorded; no changes.

**P1-2 Memory/context migration (Adjudication 4 = A)**
- Port/adapt `context-budget-check.py`, `decisions_archive.py`, `gate-context-budget.sh`, `gate-memory-digest.sh` and negative fixtures.
- Archive: move historical D entries into verbatim chunks (`D####-D####.md`, <=64 entries/<=250 KiB, contiguous ids; keep `## D50 addendum` within the D50 chunk and teach parsers/check-numbering about addenda); generate `INDEX.md`; keep active decisions tail; new decisions start D52.
- Move status detail into `history-archive.md` (copy/verify then slim; do not lose history); add `backlog.md`; keep status <8,000 B; `pitfalls.md` stays on-demand single file.
- Acceptance: `python3 scripts/context-budget-check.py` (incl. self-test) green; `gate-context-budget`/`gate-memory-digest` green; `status.md` <8,000 B; old content retrievable verbatim; existing `gate.sh` C1-C6 unaffected.

**P1-3 Single-source generator and hubs**
- Port/adapt `scripts/agents/{agent_common,agents-cli,hubs-links,mcp-links,skills-links,gate-mcp,agent-lint,test_agents}`; adapt `check-manifest.py` to PolyOrch CMake version (defer full manifest gate if not immediately used).
- Create `.agents/AGENTS.md`, `templates/{CONSTRAINTS,SKILL}.md`, `agents/targets.json` (opencode + project; generated_tracked for AGENTS.md/SKILL.md/CONSTRAINTS.md/.mcp.json/.opencode/opencode.json); add `AGENTS.md` region markers; switch SKILL.md to template generation; render `CONSTRAINTS.md`, `.mcp.json`, opencode `mcp{}`.
- Acceptance: `agents-cli.py check` = 0; `sync` twice byte-idempotent; `test_agents.py` all green; guard negative test red; generated files tracked.

**P1-4 Rule mount slimming**
- Sync/add common rules per N9; split `edit-safety.md` into slim core + `on-demand/edit-safety-details.md`; add C7/C8 conventions with checks; update `instructions[]` to §6.2 set.
- Acceptance: `gate-context-budget` reports instructions <=65,536 B; adapted `gate-i18n` green; `gate.sh` C1-C6 green; existing test baseline unchanged.

**P1-5 MCP (Adjudication 2 = B) and opencode alignment (Adjudication 6 = A + amendment)**
- Create `.agents/mcp.json` with all three local servers enabled: `local-codegraph`, `local-playwright`, `local-serena`; create `.agents/pixi.toml` (and lock) with serena env/task and use explicit `--manifest-path .agents/pixi.toml` (no root `pixi.toml`); pin versions codegraph 1.6.2, playwright 0.0.82, serena 2.1.0; add clangd and CMake language-server LSP entries alongside existing LSP; `mcp_cli.py setup` installs Playwright Chromium for the pinned package.
- Write `mcp-servers.json`, `mcp_cli.py` (npm local prefix + pixi env; idempotent; Chromium install/status; SKIP 3 on missing tool/browser), `mcp-launch.sh`, `mcp-serve.mjs`, `serena-launch.sh`, `mcp_probe.py` (real JSON-RPC `browser_navigate` about:blank); generate `.mcp.json` and opencode `mcp{}`.
- Align `.opencode/opencode.json` with OpenDIADS fields: policies (deny all providers except new-api; allow skill/mcp/plugin), permissions (subagent allow, external_directory ask), watcher ignores, `skills: [".agents/skills"]`, references (memorys/rules), commands (`audit`/`review`/`lesson`), default_agent build; plugins only `@dietrichgebert/ponytail@5.3.3` + `context-mode@2.2.4` (remove `oh-my-openagent` and `superpowers`); use the working `plugin` key (singular; OpenDIADS' `plugins` key treated as stale); provider restriction via `policies` (drop duplicate `enabled_providers`); model/compaction aligned to OpenDIADS (`new-api/max`, keep tokens 15000, buffer 15%); retain/extended LSP block; sanitize internal IP from `agent-model-tiers.md`; retire unreferenced wrappers after verification.
- Acceptance: `gate-mcp.py` and `mcp-links.py check` green; ghost server injection red -> sync removes -> green; `opencode.json` valid JSON; `agents-cli check` green; enabled MCP handshakes pass (codegraph/playwright/serena as installed; missing tool gives visible SKIP; `mcp_probe.py local-playwright` real `browser_navigate` passes; missing browser gives visible SKIP); no internal IP in docs/opencode files (grep for the internal gateway IP literal returns nothing).

### P2 — Gates, lints, hooks, CI

**P2-1 Tri-state gate registry**
- Port `scripts/check.sh`, `lib/gate-protocol.sh`, `lib/gate-runner.sh`, `gate-selftest.sh`; wrap `scripts/gate.sh` as a legacy leg with explicit `gate_ok`/`gate_fail` adapter (preserve C1-C6 + offline suite); `--list` drives `CONSTRAINTS.md`.
- Acceptance: `bash scripts/check.sh --list`; `--strict` green (skips visible/whitelisted); `gate-selftest.sh` negative checks green; report artifacts generated.

**P2-2 Generic lints/gates (N16/N18)**
- `gate-i18n.sh` (C4-adapted roots/exemptions; self-test plant/remove/marked line), `check-numbering.sh` (D50 addendum-compatible; PIT/C unique), `check-commit-shape.sh` (new commits; Adjudication 3 = A), `context-budget`/`memory-digest`/`gate-ruling-evidence` (evidence floor for new D entries only), `check-promises.py`, `check-docs-links.py`, `scripts_lint.py`, `check_generated_tracked.py`, `rule-ref-lint.py` (allowlist historical external PIT refs), `check-manifest.py` (CMake version single source), `gate-doc-recon.sh` (PolyOrch stale claims).
- Acceptance: each new gate has a negative test observed red then green; `check.sh --strict` green; baseline tests unchanged.

**P2-3 Hooks and CI**
- Add `scripts/hooks/pre-commit` (`agents-cli.py check --staged`), `commit-msg` (`check-commit-shape.sh`), `scripts/install-hooks.sh`; add `.github/workflows/ci.yml` strict mirror with pinned action SHAs and artifact upload; commit range check only new commits (history grandfathered).
- Acceptance: simulated staged generated drift rejected; valid commit message passes; CI command runs locally.

### P3 — Content: skills, rules, roles/teams, remaining config

**P3-1 Skills and TRIGGERS (Adjudication 1 = A)**
- Sync existing 5 overlapping skills to OpenDIADS newer versions; add OpenDIADS remaining skills adapted; add `openspec-explore/propose/verify` from donors; add generic increments (`ai-slop-cleanup`, `constraint-driven-development`, etc.) per §3.2; reject domain/duplicate skills; clean donor domain text/Chinese; preserve prose/attribution; fix `repo-audit` vs `ecosystem-scan` registry row; generate `TRIGGERS.md` with one owner row per skill; register skills in `SKILL.md` template output.
- Acceptance: `skills-links.py check` 0 findings; strict YAML; all `/skill` refs resolve; `gate-i18n` green; licenses/attribution manually verified.

**P3-2 Rules content completion**
- Finish common rule sync; sync Rust pack and adapt commands; sanitize all ported content; ensure no domain leftovers; validate citations via `rule-ref-lint`.
- Acceptance: rule-ref-lint green (with allowlist), C1/C4/C6 checks green, no dangling references.

**P3-3 Roles/teams/agent-lint (Adjudication 5 = A)**
- Create 6 role files with frontmatter + `My acceptance:` lines; 3 team files; merge deeper `agent-lint` checks.
- Acceptance: `agent-lint.py` 0 findings; negative fixtures red; team members all exist.

**P3-4 MCP/LSP/skill-runtime verification and optional items**
- Run mcp setup/status/install; verify browser and serena env; verify LSP entries; clean legacy wrappers; finalize docs sanitized. If optional skills deferred, record them in backlog/memory.
- Acceptance: `mcp status` shows expected state; handshake tests pass; opencode loads; no untracked generated drift.

### P4 — Closure and full verification

- Run: `agents-cli.py check`, `scripts/check.sh --strict`, `test_agents.py`, `gate-selftest.sh`, `scripts/gate.sh` (legacy C1-C6 + offline suite), `tests/run.sh`, `scripts/ctest.sh`, existing matrix if available; compare against P1 baseline (environment-conditioned skips documented, never hidden).
- Check: instruction/status/AGENTS/doc budgets; skill/TRIGGER counts; role/team lint; generator idempotence; no `.refinfo` edits; no unmarked CJK/domain leakage/internal IP; only intended git changes.
- Update memory: status <8 KB, decisions append a new entry (D52+), conventions add C7/C8, docs/governance/CONTEXT-BUDGET.md generated; commit/push only on explicit user request.

---

## 8. Acceptance commands and rollback

```bash
python3 scripts/agents/agents-cli.py check
python3 scripts/agents/agents-cli.py sync   # second run must be byte-identical
python3 scripts/agents/test_agents.py

python3 scripts/context-budget-check.py
bash scripts/gate-context-budget.sh
bash scripts/gate-memory-digest.sh
wc -c .agents/memorys/status.md AGENTS.md
# status < 8000; instructions total <= 65536; AGENTS <= 16384

python3 scripts/agents/skills-links.py check
python3 scripts/agents/agent-lint.py
python3 scripts/agents/gate-mcp.py
python3 scripts/agents/mcp-links.py check
python3 scripts/agents/mcp_probe.py local-playwright  # real browser navigate; visible SKIP when browser/tool absent

bash scripts/check.sh --list
bash scripts/check.sh --strict
bash scripts/gate-selftest.sh

bash scripts/gate.sh
bash tests/run.sh
bash scripts/ctest.sh
```

Rollback:
- New files: delete. Modified files: `git checkout HEAD -- <paths>`. Plan document is now tracked; revert normally if needed.
- Memory migration: copy to archive/chunks first, verify retrievability, then slim originals; rollback restores original `status.md`/`decisions.md` (history never lost).
- Before generator takes over `opencode.json`, save original; rollback restores it + removes generator/templates.
- Product files `cmake/`/`tests/cases/` untouched; no product rollback needed. Remove hooks/CI and restore `.git/hooks` if needed.

---

## 9. Open items / risks

### Resolved adjudications (2026-12-18)

All eight walked adjudications are resolved: 1=A, 2=B, 3=A, 4=A, 5=A, 6=A+amendment, 7=A, 8=B. Review follow-up adjudications R1=A, R2=A, R3=A are resolved (§5.3). No adjudication was skipped.

### Remaining before/at execution

- **Execution authorization:** explicit user confirmation is still required per PolyOrch Execution Gate; phased approval (e.g. P1 only) is allowed.
- **Execution details to settle during P1/P3 without reopening adjudications:** exact pins/tasks in `.agents/pixi.toml` for serena/playwright and the Chromium cache location; exact clangd/CMake LSP package availability and install fallback; commit-shape CI range behavior for first push/manual runs; final adapted commands in each skill; exact skill description lengths under 1024 chars; how `docs/plans/README.md` is maintained if added later.
- **Deferred with triggers:** full `status.json`/`status-render`/traceability ledger (trigger: machine-readable present-state or public status views needed); `observability-and-instrumentation` skill (trigger: observable runtime surface); `performance-optimization`/`test-harness`/`archify`/`ast-grep-rewrites`/`branch-isolation-and-closeout` optional skills; CMake rule pack (trigger: need to codify PolyOrch CMake conventions beyond existing rules); `oh-my-openagent.jsonc` model alias routing (trigger: gateway aliases verified).

### Main risks

- Large P1 change surface (memory split + generator takeover + instructions rewrite): execute in the P1-2 -> P1-3 -> P1-4 order, verify each step, stop on failure.
- Legacy `gate.sh` result-free exit vs tri-state runner: adapter must report structured result; never let a silent exit count as ok.
- Numbering/parser compatibility: `D50 addendum`, historical external PIT references, C0-C6 numbering must not be broken; `rule-ref-lint` needs allowlist/migration strategy.
- Donor language/domain/privacy leakage: sanitize Chinese text, internal IPs, donor product/domain terms before landing; avoid naming the sibling project in formal docs (C6).
- Missing tools (node/pixi/playwright/serena/LSP servers) must produce explicit SKIP (exit 3) or fail in strict mode; never silent green.
- Existing PolyOrch test baseline may include environment-conditioned skips/failures; capture current baseline before judging regression; do not reuse old pass counts.
- Fixtures placement: keep gate fixtures out of `tests/cases/t-*.cmake` globs and `tests/run.sh` loops.

---

## 9.1 Execution record (2026-12-18)

Landed on `feat/agent-governance-port`:
- `.agents/` single source, templates, targets, MCP registry, 6 roles + 3 teams, 45 skills + TRIGGERS (at landing; see §9.2 for the post-audit skill retirement).
- Memory split: status digest 5,042 B at landing (point-in-time snapshot), history archive, backlog, decisions D1-D51 chunk + INDEX, active D52 at landing (later D53-D55 appended).
- `scripts/agents/` modular generator + MCP lifecycle (including Chromium install/status), `scripts/check.sh`
  tri-state registry (current count via `bash scripts/check.sh --list`) + `scripts/lib/` protocol, generic lints/selftests, hooks, CI workflow.
- Rules: common communication/tool-routing/docker/constraints/agents/lesson-memory/testing/edit-safety
  split; C7-C9 added; `docs/governance/CONTEXT-BUDGET.md` generated.
- OpenCode aligned with OpenDIADS values while using the working `plugin` key; `oh-my-openagent` and
  `superpowers` removed; policies/permissions/watcher/skills/references/commands/model aligned; LSP
  extended with clangd and CMake language server; internal gateway literal removed.

- Follow-up repair (after comprehensive audit): adapted donor-specific skills/common rules, fixed LSP wrapper/config, added bootstrap + CI commit-range/pinned-env, added `gate-ruling-evidence`, `agents-links`, `mcp-probe`, strengthened manifest/generated-tracked/MCP gates, and synced memory/docs paths.

- User-directed front door: `polyorch.sh` (static-first `-h`/`version`/`init`/`agents`/`mcp`/`check`/`ci`/`gate`, forwarded tasks via `POLYORCH_TOOLCHAIN=auto|pixi|native` into `.agents/pixi.toml`); `scripts/check-entry.sh` contract gate wired as the `entry` required leg; fixed `.agents/pixi.toml` task paths to `../scripts/...` because pixi runs tasks with the manifest directory (`.agents/`) as cwd (this also repaired the serena task).

Verified: `bash scripts/check.sh --strict` green `ok=23 skip=0 optional_skip=1 fail=0` across 24 legs with `ruling-evidence`, `agents-links`, `mcp-probe` and `entry` legs (`legacy-gate` optional skip: ninja/cxx/cargo absent); `python3 scripts/agents/test_agents.py` green 15/15; `scripts/gate.sh` C1-C6 green; product suite baseline unchanged (`pass=84 fail=15 skip=50`, environment-class baseline failures pre-existing). Host provisioning completed: `mcp setup` / `.agents/pixi.lock` resolution done and all three MCP handshakes pass; optional/deferred items remain as listed in §9.

---

## 9.2 Post-audit adjudications (2026-12-18, user-adjudicated one by one)

After the full repo-audit (`/repo-audit full`) the five adjudication points were decided one by
one; results recorded as D55:

1. **Skills ownership — B**: retire `ecosystem-scan`; `repo-audit` is the single owner of local
   audit + external ecosystem scan; trigger row consolidated, `doc-audit` and `skill-router`
   references updated.
2. **OpenSpec skills — A**: remove the six `openspec-*` skills (no OpenSpec CLI in the repo;
   stale CLI-generated copies with donor paths); no OpenSpec CLI adopted.
3. **Stray tracked files + gate blind spot — B**: delete tracked root `keyword` and the
   `tests/build --package .../` scratch directory; extend C4 to all text files including
   extensionless and `.cmake` (translated one unmarked comment in `cmake/PolyOrchRustHelpers.cmake`);
   add `scripts/check-tree-hygiene.py` + `tree-hygiene` leg (root/tests allowlists, whitespace-free
   paths).
4. **Doc inventory drift — B**: sync `AGENTS.md` STRUCTURE/metadata/commands to the tracked tree
   and remove volatile header fields; sync `.agents/rules/README.md`; add
   `scripts/agents/check-inventory.py` + `inventory` leg; C10 added; duplicated checks removed
   from AGENTS in favor of `.agents/memorys/conventions.md`.
5. **External P2 candidates — A**: defer skill behavior evals, OpenCode completion-gate plugin,
   deterministic anti-slop gate, and MCP offensive review skill to `.agents/memorys/backlog.md`
   with re-evaluation triggers.

Execution evidence: `bash scripts/check.sh --strict` (current count in `.agents/memorys/status.md`);
negative self-tests in `scripts/gate-i18n.sh`, `scripts/check-tree-hygiene.py`, and
`scripts/agents/check-inventory.py`.

---

## 10. Appendices

### Appendix A — OpenDIADS 46 gate legs classification

- **Reusable/adaptable generic:** `gate-i18n`, `i18n-selftest`, `skill-lint`, `gate-agents`, `gate-mcp`, `numbering`, `memory-digest`, `ruling-evidence`, `doc-currency` (partial/deferred), `context-budget`, `doc-recon`, `commit-shape`, `gate-selftest`, `manifest` (rewrite for PolyOrch), `entry` (adapted to `polyorch.sh`).
- **Reject / OpenDIADS product-specific:** `license`, `deps`, `gjb-subset`, `rte-version`, `lockstep`, `provenance`, `traceability`, `contract-sync`, `verification-baseline`, `scheduling-contract`, `data-handling`, `cargo-check`, `cargo-test`, `cargo-lint`, `p1-preflight`, `p1-1-bytecode`, `p1-2-bindgen`, `p1-3-wrapper`, `p1-4-st-frontend`, `p1-5-codegen`, `p1-6-sim-ring`, `p1-7-cli`, `p1-8a-shim`, `p1-9a-dap`, `p1-exit`, `p2-1-crosscheck`, `p2-exit`, `plant`, `p2-2-idempotence`, `p2-5-formats`, `p2-4-vendor`.

### Appendix B — Skill disposition summary

See §3.2 for the complete 69-skill table. Summary:
- **Keep/rebase existing:** `adjudication-walkthrough`, `doc-audit`, `lesson-review`, `skill-router`, `think-before-act`, `book-to-skill`, `ecosystem-scan`, `openspec-apply-change`, `openspec-archive-change`, `openspec-sync-specs`.
- **Add from OpenDIADS 33:** `api-interface-design`, `brainstorming`, `code-review-and-quality`, `code-simplification`, `context-engineering`, `debugging-and-error-recovery`, `decision-lenses`, `deprecation-and-migration`, `documentation-and-adrs`, `executing-plans`, `expert-panel-review`, `incremental-implementation`, `mechanism-porting`, `parallel-subagent-delivery`, `plan-brief`, `repo-audit`, `repo-triage`, `reuse-first`, `rust-engineering`, `rust-patterns`, `rust-testing`, `security-hardening`, `shipping-and-launch`, `skill-authoring`, `source-driven-development`, `test-driven-development`, `writing-plans` (adapt as needed; `observability-and-instrumentation` deferred/adapted).
- **Add from donors:** `openspec-explore`, `openspec-propose`, `openspec-verify`, `ai-slop-cleanup`, `constraint-driven-development`; optional: `archify`, `ast-grep-rewrites`, `branch-isolation-and-closeout`, `browser-testing` (cleaned), `ci-cd-automation` (rewritten), `performance-optimization` (deferred/adapt), `test-harness` (deferred).
- **Reject:** `design-library`, `design-system`, `ui-conformance`, `ui-ux-review`, `weaknet-testing`, 7 `ref-*`, `review-hardcode` (duplicate), `planning-and-task-breakdown` (duplicate), `subagent-orchestration` (duplicate), `skill-creator` (duplicate), `openspec-apply`/`openspec-archive` (aliases), `lsp-code-analysis` (absorbed into `tool-routing.md`).

### Appendix C — Script disposition

| Script/target | Source | Disposition | Note |
|---|---|---|---|
| `agent_common.py`, `agents-cli.py`, `hubs-links.py`, `mcp-links.py`, `skills-links.py` | OpenDIADS | Port/adapt | Core generator; adapt PolyOrch paths/templates/skill set |
| `gate-mcp.py`, `agent-lint.py`, `test_agents.py` | OpenDIADS | Port/adapt | Two-way lock, role schema, generator negative tests |
| `mcp_cli.py`, `mcp-launch.sh`, `mcp-serve.mjs`, `mcp-servers.json` | OpenDIADS | Port/adapt | npm local prefix; `.agents/pixi.toml` serena env; Playwright Chromium install/status; missing tool/browser SKIP 3 |
| `check-manifest.py` | OpenDIADS | Adapt | CMake `project(PolyOrch VERSION ...)` single source, not Cargo |
| `scripts/check.sh`, `lib/gate-protocol.sh`, `gate-runner.sh`, `gate-selftest.sh` | OpenDIADS | Port/adapt | Tri-state protocol; wrap legacy `gate.sh` |
| `gate-i18n.sh`, `check-numbering.sh`, `gate-context-budget.sh`, `context-budget-check.py`, `decisions_archive.py`, `gate-memory-digest.sh`, `gate-ruling-evidence.sh`, `gate-doc-recon.sh`, `check-commit-shape.sh` | OpenDIADS | Port/adapt | Adapt C numbering/history/budget; status-render/traceability deferred |
| `check_promises.py`, `check_generated_tracked.py`, `scripts_lint.py`, `rule_ref_lint.py`, `check_docs_links.py`, `agent_lint.py` (deep) | MediaServo/ModuKit/donor V | Adapt | Supplemental quality gates; allowlists/path adapt |
| `mcp_probe.py` | MediaServo | Adopt/adapt (P1/P2) | Real JSON-RPC handshake + `browser_navigate` probe for enabled servers |
| `cli.py` (1157 lines) | MediaServo | Reject | Use modular generator |
| `memory-aggregate.py`, `skills-index.py`, `constraints-index.py` | ModuKit | Reject | Covered by `hubs-links.py` |
| `check_memory_ownership.py`, `check_no_parent.py`, full `rules_lint.py`, `verify-codebuddy-host.py` | MediaServo/ModuKit | Reject/partial adapt | Submodule/host-specific; C6 covers cross-project naming |
| OpenDIADS product gates (GJB/RTE/lockstep/provenance/traceability/contract-sync/verification/scheduling/data/p1-p2/plant) | OpenDIADS | Reject | No PolyOrch product surface |
| `init-mcp-openspace.mjs`, old `init-mcp-codegraph.mjs` | PolyOrch current | Retire after verification | New registry/launcher takes over; keep `init-lsp-wrap.mjs` |
| `opendiads.sh`, `scripts/check-entry.sh` | OpenDIADS | Adapt | `polyorch.sh` front door (static-first commands + toolchain forwarding; `init` = hooks + agents sync); `scripts/check-entry.sh` as the `entry` leg |
| `scripts/gate.sh`, `scripts/gate-gen.py`, `scripts/ctest.sh` | PolyOrch current | Keep + wrap | Preserve C1-C6 and suite; register as legacy leg |

### Appendix D — Explicit don't-copy list

- OpenDIADS product-specific: GJB 5369/MISRA, RTE version, lockstep, contract-sync, verification-baseline, scheduling-contract, data-handling, provenance manifest, P1/P2 batch acceptance, plant gate, OpenDIADS task/argv set, full status.json/traceability stack.
- MediaServo product/identity: MediaServo/mediasoup/WebRTC/SFU/weaknet/design library, `cxw@` commit identity, stub product content.
- AUDESYS/weftik: NocoBase guide, Chinese skill guide, industrial `ref-*` skills.
- Any donor: internal IP/hostnames, personal paths, `.refinfo` content, unsanitized Chinese configuration, donor D/PIT/C IDs misused as local ids.
