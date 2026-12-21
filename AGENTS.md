# PROJECT KNOWLEDGE BASE

**Updated:** 2026-12-21

## OVERVIEW

PolyOrch — a scalable build orchestrator for polyglot monorepos, providing adapter-based
integration for heterogeneous build systems, environments, and package managers.
The target architecture (D56-D62) is a standalone **Rust workspace CLI** (`polyorch`)
driven by static TOML (`polyorch.toml`): native tools/manifests stay authoritative;
built-in `copy`/`link` operations and an embedded QuickJS JS script runner live in one
Rust binary; four orthogonal extension faces (BuildAdapter, Toolchain/EnvironmentProvider,
DependencyProvider, ExecutionProvider) compose independently; explicit typed `needs`
define cross-target edges; lock/frozen/provenance/diagnostics are first-class.

The next-generation implementation **has not started**: it lands on a new long-lived branch
(working name `next`) as a direct replacement with no compatibility layer (D61/R1). The
current tracked tree still carries the old **CMake helper surface** (`cmake/`, old tests/
examples), which is **maintenance-only** until v0.1.0 cutover/archival. Xmake is reference
corpus + package-management source only (not an engine/adapter).

## STRUCTURE

```
PolyOrch/
├── README.md / README_zh.md / LICENSE / .gitattributes / .gitignore
├── AGENTS.md      # agent knowledge base — loaded every turn
├── SKILL.md       # generated skills registry
├── CONSTRAINTS.md # generated constraints hub (from check.sh --list)
├── CMakeLists.txt # old-line project version single source (0.9.2)
├── bootstrap.sh / polyorch.sh   # bootstrap + execution front door (old line)
├── package.json / package-lock.json
├── .mcp.json      # generated project MCP config
├── .github/       # workflows (ci.yml, nightly.yml)
├── .opencode/     # opencode config, agent-model-tiers.md, lsp-launch.sh, init-lsp-wrap.mjs
├── .omo/          # omo.jsonc (git-excluded plans/session state elsewhere under .omo/*)
├── cmake/         # old-line CMake helper surface (maintenance-only)
├── docs/          # README, frozen whitepaper.md, target architecture.md, tutorials.md
│   ├── derived/   # working product surface (adapters/cli/environment/outline/etc.)
│   ├── modules/   # target internals reference (contract/workflow/errors/tests/surfaces)
│   ├── reference/ # externally sourced profiles + xmake-skills/ vendored corpus
│   ├── governance/# generated CONTEXT-BUDGET + reuse-first projection
│   └── plans/     # governance plan + next-gen-orchestrator (WHITEPAPER/ARCHITECTURE/DESIGN/PLAN)
├── examples/      # old-line example families (maintenance-only)
├── pkg-deps/      # old-line package-source fixtures
├── scripts/       # front-door/gate/helper scripts + scripts/agents/ governance + lib/ + hooks/
├── tests/         # old-line cases/fixtures/gates/run.sh/CMakeLists.txt (maintenance-only)
└── .agents/
    ├── AGENTS.md  # governance subtree hub
    ├── memorys/   # status / conventions / decisions (+chunks) / pitfalls / backlog / history-archive
    ├── rules/     # common + on-demand + 13 language/domain packs (see rules/README.md)
    ├── skills/    # 38 project skills + TRIGGERS.md (generated registry below)
    ├── agents/    # 6 roles + targets.json
    ├── teams/     # 3 team files
    ├── templates/ # generated hub templates
    ├── mcp.json / mcp.local.json.example
    └── pixi.toml / pixi.lock  # governance toolchain env
```

## WHERE TO LOOK

| Task | Location | Notes |
|---|---|---|
| What PolyOrch is / product surface | `docs/derived/` | target working surface: adapters/providers, CLI/config, environment/platforms, outline |
| Target architecture + diagrams | `docs/architecture.md` | D56-D62 baseline; detailed contracts under `docs/plans/next-gen-orchestrator/` |
| Detailed contracts | `docs/plans/next-gen-orchestrator/DESIGN.md` | schemas, traits, protocol, CLI, tests, release, C2 evidence notes |
| Implementation plan/phases | `docs/plans/next-gen-orchestrator/PLAN.md` | Phase 0-3, acceptance, risks, open items |
| Decision rationale / adjudications | `docs/plans/next-gen-orchestrator/WHITEPAPER.md`, `.agents/memorys/decisions.md` | D56-D62 latest; frozen v1.0 record is `docs/whitepaper.md` |
| Target module reference | `docs/modules/00-overview.md` | contracts, workflow, error model, tests, planned surface inventory, third-party face |
| Current project state | `.agents/memorys/status.md` | current tree status vs target; verification records |
| Binding rules + runnable checks | `.agents/memorys/conventions.md` | C0-C10 executable checks |
| Known traps | `.agents/memorys/pitfalls.md` | |

## CONVENTIONS

Deviations that actually bind here. Runnable checks live in `.agents/memorys/conventions.md`.

- **All artifacts are English** — docs, comments, memory, skill files, config comments, commits.
  Chinese is permitted only in AI chat, plan documents under `.omo/` (git-excluded), and
  `README_zh.md`. See C4.
- **Canonical strings — byte-exact, never retranslate:**
  - `A scalable build orchestrator for polyglot monorepos.`
  - `Adapter-based integration for heterogeneous build systems, environments, and package managers.`
  - `面向多语言 monorepo 的可扩展构建编排器。`
- **`PolyOrch`** (camel, Poly + Orch) for brand/titles; **`polyorch`** (lowercase) for CLI,
  package, and import names. Acronym **PBOS**.
- **Authority is federated.** `docs/whitepaper.md` is the frozen v1.0 record, not the
  arbiter; `docs/derived/` is the working product surface; `docs/architecture.md` +
  `docs/modules/` are the target design baseline; `docs/plans/` holds tracked plans. External
  facts need primary sources (`(source: <primary source>, <date>)`) or `TBD` (C2).
- **Target boundaries (D56-D62):** static TOML + explicit typed `needs` only (no auto
  cross-target manifest inference; no `[workspace] members`, singular `[target.*]`,
  untyped `deps`, target outputs, or TOML conditions/interpolation in v1); explicit
  `env`/`deps`/`exec` bindings (host-first; Phase 2 managed store only `pixi`/optional
  `uv`); one embedded QuickJS JS script stack and one Rust operation registry for
  built-in `copy`/`link` (no external Python/Node/Lua orchestration runtime, no duplicate
  script libraries, no arbitrary JS shell/child-process host binding); no task cache/CAS/
  Bundle/TUI/Web/IDE in v1; Linux x64 + Pixi v1, CI evidence before other platforms.
- **Unknowns are marked `TBD`** rather than guessed.
- **Relative links only** between docs (`./x.md`).

## ANTI-PATTERNS (THIS PROJECT)

- **Do not invent facts.** No version numbers, dates, benchmarks, API/trait names, or features
  absent from decisions/design; every external claim carries a primary source or `TBD`.
- **Do not reintroduce MediaServo / mediasoup / WebRTC content.** It was deliberately removed
  (see D1). `.agents/rules/*` must stay domain-neutral and `.agents/skills/*` must stay free of
  that removed domain — a gate checks both. The 58 vendored `xmake-*`/`xrepo-*` skills live
  outside the scanned surface under `docs/reference/xmake-skills/` (D31), provenance in
  `XMAKE-ATTRIBUTION.md`.
- **Do not write forbidden literals into a directory a gate scans.** A check that scans a file
  which lists its own forbidden patterns self-matches. See PIT-1.
- **Do not treat roadmap summaries as shipped.** D56-D62 docs describe a target; Phase 0/1
  implementation has not started; old CMake line is maintenance-only.
- **Do not add forbidden v1 architecture:** no external orchestration interpreter/Boa, no
  duplicate copy/link implementations, no auto-inferred cross-target edges, no TOML
  condition language, no implicit adapter tool discovery/mode, no v1 cache/CAS/Bundle/TUI,
  no old CMake compatibility API in new crates.
- **Do not edit before confirmation.** The Execution Gate in
  `.agents/rules/common/development-workflow.md` is binding.

## COMMANDS

```bash
./polyorch.sh -h                 # front door: version/init/agents/mcp/check/ci/gate + forwarded tasks
bash scripts/check.sh --strict   # governance gates (single census: bash scripts/check.sh --list)
bash scripts/gate.sh             # C1-C6 conventions + old-line product suites
bash tests/run.sh                # old-line offline CMake case suite (maintenance baseline)
python3 scripts/agents/agents-cli.py check   # generated-layer drift (repair: sync)
```

Executable C0-C10 checks live verbatim in `.agents/memorys/conventions.md`; do not
duplicate them here. `bash scripts/check.sh --list` is the single leg census. Next-generation
Rust workspace commands (cargo fmt/clippy/test, schema/diagnostic gates) arrive with Phase 0/1.

## NOTES

- **macOS case-insensitive filesystem gotcha:** `.agents/rules/common/agents.md` is loaded by
  opencode as `AGENTS.md` for that directory. Renaming or moving it silently changes the
  instructions agents receive.
- **The git state has been misdescribed before — verify it, do not trust memory.** The repository
  has an initial commit (`53daae9`, 2026-09-20), so `HEAD` exists and `git restore`/`git checkout`
  work normally. Check `git log` and `git status` before any git recovery action.
- **Two lines share this repository.** Old CMake line: maintenance-only (D16/D61) on the
  original branch; new line: branch `next` after Phase 0 adopts the D56-D62 Rust/TOML
  architecture, removes the old product tree, and eventually promotes at v0.1.0 with a manual
  migration guide and archived old line (D61/R1). No compatibility layer.
- **Script runtime (D62/S1):** embedded QuickJS is the single v1 JS script stack, statically
  linked with isolated runner/limits; no external Python/Node/Lua orchestration runtime; Boa
  rejected; Starlark backlog only. Native tools/toolchains remain environment-provided
  (Pixi v1 + explicit `system` fallback, host-first discovery; Phase 2 narrow managed store
  `pixi`/optional `uv` only).
- **`.agents/rules/` and `.agents/skills/` are ported toolchain, not project opinions.** Only
  `rules/common`, `rules/*` language sets, and the ported generic skills survived the port;
  14 domain skills and 2 disguised-domain rules (`platform.md`, `docker.md`) were removed.
  The set later grew `doc-audit` (ported, see `decisions.md` D9) plus project-authored skills;
  `SKILL.md` 2a is the authoritative registry.
  Separately, 58 `xmake-*` / `xrepo-*` skills are a vendored third-party set pinned to an
  upstream commit — see `docs/reference/xmake-skills/XMAKE-ATTRIBUTION.md`. They are not part
  of the port, and since 2026-10-08 (D31) they are not loader-active either: reference corpus
  only.

<!-- BEGIN:agents-skills -->
## SKILL DIRECTORY (38 skills; triggers in .agents/skills/TRIGGERS.md)

| Skill | Purpose |
|---|---|
| `adjudication-walkthrough` | One-at-a-time adjudication protocol. |
| `ai-slop-cleanup` | Remove AI-generated noise from this repo's code and docs: comments that restate the cod... |
| `api-interface-design` | Contract-first interface design for polyglot projects: Rust trait boundaries, the C ABI... |
| `book-to-skill` | Converts books and documents (PDF, EPUB, DOCX, HTML, Markdown, plain text, RTF, MOBI/AZ... |
| `brainstorming` | Socratic pre-build exploration: find out what the partner actually wants, and why, befo... |
| `browser-testing` | Browser-side verification workflow using Playwright MCP: boot the page, check console e... |
| `ci-cd-automation` | Generic CI/CD pipeline management: Docker compose services, GitHub Actions gates (fmt/c... |
| `code-review-and-quality` | Code review and quality for this engine: five-axis review, severity labels (Nit/Optiona... |
| `code-simplification` | Reduce complexity in CMake, shell, Python and Rust/TS helper code. |
| `constraint-driven-development` | Constraint-driven development for this engine: one quality-gate source of truth (CONSTR... |
| `context-engineering` | Route language-specific rules to the right code in a multi-language workspace. |
| `debugging-and-error-recovery` | Systematic debugging and error recovery for this engine: reproduce, localize, narrow (b... |
| `decision-lenses` | Three lenses are ALWAYS ON whenever options are presented for a choice: community/mains... |
| `deprecation-and-migration` | Deprecate and migrate safely in this repo: mark the old surface, publish a migration pa... |
| `doc-audit` | Audit this repository's documentation and agent system for self-consistency: decision l... |
| `documentation-and-adrs` | Record architecture decisions and keep docs consistent in this repo: D-series entries i... |
| `executing-plans` | Execute an implementation plan inline, task by task, in the current session: ledgered r... |
| `expert-panel-review` | Run a bounded multi-role review of one plan, decision, or conclusion. |
| `incremental-implementation` | Thin vertical slice methodology — implement→test→verify→commit per slice, each leaving... |
| `lesson-review` | Batch session review: systematically extract lessons learned and write them to project... |
| `mechanism-porting` | Execute a user-ruled adoption of an external mechanism: verify the source, extract the... |
| `observability-and-instrumentation` | Add useful diagnostics to PolyOrch helpers and scripts: clear STATUS/error messages, st... |
| `parallel-subagent-delivery` | Dispatch a multi-task plan to subagents: one fresh implementer per task, a spec-and-qua... |
| `plan-brief` | Compress one plan document into a browsable brief: status card, condensed ruling ledger... |
| `repo-audit` | Whole-repo 10-domain engineering audit + eight-asset governance inventory (2D) + increm... |
| `repo-triage` | Layer triage for an ambiguous task in PolyOrch: map the ask to cmake helpers, tests, ex... |
| `reuse-first` | Borrow before build: prove the existing supplier face (a script verb, crate, helper, co... |
| `rust-engineering` | Rust engineering workflow for PolyOrch Rust helpers and examples: fmt/clippy/test gates... |
| `rust-patterns` | Idiomatic Rust patterns, ownership, error handling, traits, concurrency, and best pract... |
| `rust-testing` | Rust testing patterns including unit tests, integration tests, async testing, property-... |
| `security-hardening` | Security audit and hardening: OWASP Top 10 checks, hardcoded secrets/ports/URLs scan (m... |
| `shipping-and-launch` | Release and launch checklist for this engine: full ci green (gate count lives in script... |
| `skill-authoring` | Add, revise, or retire a project skill in .agents/skills: frontmatter, registry row, ho... |
| `skill-router` | Analyze user intent and output a recommended skill list. |
| `source-driven-development` | Ground every external dependency decision in official docs. |
| `test-driven-development` | Red-green-refactor for this engine: write the failing test first, make it pass minimall... |
| `think-before-act` | Meta-constraint: investigate before acting, present options for user approval, do not a... |
| `writing-plans` | Write implementation plans a fresh engineer could execute without seeing the codebase o... |
<!-- END:agents-skills -->

<!-- BEGIN:agents-memory -->
## MEMORY DIGEST (generated summary; full text on demand)

- D63: latest decision (see [`.agents/memorys/decisions.md`](.agents/memorys/decisions.md) and [`.agents/memorys/decisions/INDEX.md`](.agents/memorys/decisions/INDEX.md))
- Corpus: 67 D entries (D1-D63); 1 verbatim chunks (D1-D51) + active tail D52-D63; full history via `.agents/memorys/decisions/INDEX.md`.
- Read on demand: `.agents/memorys/pitfalls.md`, `.agents/memorys/backlog.md`, full decisions history via chunks/INDEX only.
<!-- END:agents-memory -->
