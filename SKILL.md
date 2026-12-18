# PolyOrch Skills Registry

> Single source: `.agents/skills/<name>/SKILL.md`. Trigger ownership: `.agents/skills/TRIGGERS.md`.
> Mounted natively via `.opencode/opencode.json` `skills`. Generated from
> `.agents/templates/SKILL.md` + `.agents/skills/*/SKILL.md`; never hand-edit (C7).

## Layer 1 — Plugin skills (not versioned with this repository)

Loaded by the plugins declared in `.opencode/opencode.json` → `plugin`:
`ponytail` (over-engineering review / lazy-solution discipline) and `context-mode`
(sandboxed context processing and an indexed knowledge base).

## Layer 2 — Project skills (`.agents/skills/`, versioned with this repository)

<!-- BEGIN:skill-registry -->
| Skill | Purpose |
|---|---|
| `adjudication-walkthrough` | One-at-a-time adjudication protocol. |
| `ai-slop-cleanup` | Remove AI-generated noise from this repo's code and docs: comments that restate the code, generic summaries... |
| `api-interface-design` | Contract-first interface design for polyglot projects: Rust trait boundaries, the C ABI surface (header + c... |
| `book-to-skill` | Converts books and documents (PDF, EPUB, DOCX, HTML, Markdown, plain text, RTF, MOBI/AZW with Calibre) into... |
| `brainstorming` | Socratic pre-build exploration: find out what the partner actually wants, and why, before anything gets built. |
| `browser-testing` | Browser-side verification workflow using Playwright MCP: boot the page, check console errors, capture a scr... |
| `ci-cd-automation` | Generic CI/CD pipeline management: Docker compose services, GitHub Actions gates (fmt/check/lint/test/audit... |
| `code-review-and-quality` | Code review and quality for this engine: five-axis review, severity labels (Nit/Optional/FYI/Blocking), ~10... |
| `code-simplification` | Reduce complexity in CMake, shell, Python and Rust/TS helper code. |
| `constraint-driven-development` | Constraint-driven development for this engine: one quality-gate source of truth (CONSTRAINTS.md generated f... |
| `context-engineering` | Route language-specific rules to the right code in a multi-language workspace. |
| `debugging-and-error-recovery` | Systematic debugging and error recovery for this engine: reproduce, localize, narrow (bisect), minimal fix,... |
| `decision-lenses` | Three lenses are ALWAYS ON whenever options are presented for a choice: community/mainstream practice (with... |
| `deprecation-and-migration` | Deprecate and migrate safely in this repo: mark the old surface, publish a migration path, keep an alias un... |
| `doc-audit` | Audit this repository's documentation and agent system for self-consistency: decision liveness, cross-docum... |
| `documentation-and-adrs` | Record architecture decisions and keep docs consistent in this repo: D-series entries in .agents/memorys/de... |
| `ecosystem-scan` | Audit the .agents/ system and scan the community ecosystem for adoptable skills/rules/MCP. |
| `executing-plans` | Execute an implementation plan inline, task by task, in the current session: ledgered rulings, TDD per step... |
| `expert-panel-review` | Run a bounded multi-role review of one plan, decision, or conclusion. |
| `incremental-implementation` | Thin vertical slice methodology — implement→test→verify→commit per slice, each leaving the workspace compil... |
| `lesson-review` | Batch session review: systematically extract lessons learned and write them to project memory. |
| `mechanism-porting` | Execute a user-ruled adoption of an external mechanism: verify the source, extract the mechanism (not the p... |
| `observability-and-instrumentation` | Add useful diagnostics to PolyOrch helpers and scripts: clear STATUS/error messages, structured test logs,... |
| `openspec-apply-change` | Implement tasks from an OpenSpec change. |
| `openspec-archive-change` | Archive a completed change in the experimental workflow. |
| `openspec-explore` | Enter explore mode — a thinking partner for exploring ideas, investigating problems, and clarifying require... |
| `openspec-propose` | Propose a new change with structured artifacts (proposal, design, tasks). |
| `openspec-sync-specs` | Sync delta specs from a change to main specs. |
| `openspec-verify` | Verify that a PolyOrch change proposal was implemented correctly. |
| `parallel-subagent-delivery` | Dispatch a multi-task plan to subagents: one fresh implementer per task, a spec-and-quality review after ea... |
| `plan-brief` | Compress one plan document into a browsable brief: status card, condensed ruling ledger, ASCII task graph,... |
| `repo-audit` | Whole-repo 10-domain engineering audit + eight-asset governance inventory (2D) + increment table (3D) + gat... |
| `repo-triage` | Layer triage for an ambiguous task in PolyOrch: map the ask to cmake helpers, tests, examples, scripts/agen... |
| `reuse-first` | Borrow before build: prove the existing supplier face (a script verb, crate, helper, config, generator) can... |
| `rust-engineering` | Rust engineering workflow for PolyOrch Rust helpers and examples: fmt/clippy/test gates, unsafe/C-ABI revie... |
| `rust-patterns` | Idiomatic Rust patterns, ownership, error handling, traits, concurrency, and best practices for building sa... |
| `rust-testing` | Rust testing patterns including unit tests, integration tests, async testing, property-based testing, mocki... |
| `security-hardening` | Security audit and hardening: OWASP Top 10 checks, hardcoded secrets/ports/URLs scan (merged review-hardcod... |
| `shipping-and-launch` | Release and launch checklist for this engine: full ci green (gate count lives in scripts/check.sh --list),... |
| `skill-authoring` | Add, revise, or retire a project skill in .agents/skills: frontmatter, registry row, host activation, lint... |
| `skill-router` | Analyze user intent and output a recommended skill list. |
| `source-driven-development` | Ground every external dependency decision in official docs. |
| `test-driven-development` | Red-green-refactor for this engine: write the failing test first, make it pass minimally, then refactor, us... |
| `think-before-act` | Meta-constraint: investigate before acting, present options for user approval, do not act rashly. |
| `writing-plans` | Write implementation plans a fresh engineer could execute without seeing the codebase or the spec. |
<!-- END:skill-registry -->

## Division of labour

Rules are permanent constraints; skills are on-demand deep workflows; memory records durable
facts and decisions. Trigger boundaries and one-owner ownership live in
`.agents/skills/TRIGGERS.md`.

### Vendored third party

The 58 Xmake agent skills (Apache-2.0) are retained outside the skill loader under
`docs/reference/xmake-skills/` as reference corpus (D31), verified by C5.
