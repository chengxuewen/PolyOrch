# PROJECT KNOWLEDGE BASE

**Updated:** 2026-12-18

## OVERVIEW

PolyOrch — a scalable build orchestrator for polyglot monorepos, providing adapter-based
integration for heterogeneous build systems, environments, and package managers.
Its implementation is the **CMake helper surface** (D16; supersedes the D3 Lua/Xmake-addon
form). xmake = reference corpus + package-management source; Pixi = environment manager.

The repository carries a real CMake implementation (`cmake/`, `tests/`, `examples/`,
`scripts/`) alongside the specification docs. There is no compiled PolyOrch binary — the
deliverable is CMake code plus its fixture test suites (run.sh, matrix.sh). Xmake itself is
NOT a local dependency; it is the reference corpus and a package-management subject.

## STRUCTURE

```
PolyOrch/
├── README.md / README_zh.md / LICENSE / .gitattributes / .gitignore
├── AGENTS.md      # agent knowledge base — loaded every turn
├── SKILL.md       # generated skills registry
├── CONSTRAINTS.md # generated constraints hub (from check.sh --list)
├── CMakeLists.txt # project version single source (0.9.2)
├── bootstrap.sh / polyorch.sh   # bootstrap + execution front door
├── package.json / package-lock.json
├── .mcp.json      # generated project MCP config
├── .github/       # workflows (ci.yml, nightly.yml)
├── .opencode/     # opencode config, agent-model-tiers.md, lsp-launch.sh, init-lsp-wrap.mjs
├── .omo/          # omo.jsonc (git-excluded plans/session state elsewhere under .omo/*)
├── cmake/         # PolyOrch CMake helper surface (Rust/Node/Python/Pixi/Option/VSCodeDebug)
├── docs/          # README, whitepaper.md, architecture.md, tutorials.md
│   ├── derived/   # adapters, cli, environment, naming, competitive-analysis, outline
│   ├── modules/   # internals reference
│   ├── reference/ # externally sourced profiles (12) + xmake-skills/ vendored corpus
│   ├── governance/# generated CONTEXT-BUDGET + reuse-first projection
│   └── plans/     # tracked implementation plans
├── examples/      # 19 example families (fused/remote; nested consumers)
├── pkg-deps/      # package-source fixtures (conan tool, etc.)
├── scripts/       # front-door/gate/helper scripts + scripts/agents/ governance + lib/ + hooks/
├── tests/         # cases/, fixtures/, gates/, matrix.sh, run.sh, CMakeLists.txt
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
| What PolyOrch *is* | `docs/derived/` | the working product surface; `docs/whitepaper.md` is the frozen v1.0 record, not the arbiter |
| Architecture, layers, dataflow | `docs/architecture.md` | design baseline: invariants, sections ①-⑤, and the open decision points |
| Adapters (CMake/Xmake/Meson/Colcon) | `docs/derived/adapters.md` | the core differentiator |
| CLI + config file shapes | `docs/derived/cli.md` | `polyorch.toml`, `xmake.lua` |
| Naming, PBOS, rejected candidates | `docs/derived/naming.md` | |
| Competitors / differentiation | `docs/derived/competitive-analysis.md` | |
| Roadmap | `docs/derived/outline.md` | milestones are PROPOSALS, not commitments |
| Current project state | `.agents/memorys/status.md` | |
| Binding rules + runnable checks | `.agents/memorys/conventions.md` | |
| Why decisions were made | `.agents/memorys/decisions.md` | |
| Known traps | `.agents/memorys/pitfalls.md` | |

## CONVENTIONS

Deviations that actually bind here. Runnable checks live in `.agents/memorys/conventions.md`.

- **All artifacts are English** — docs, comments, memory, skill files, config comments, commits.
  Chinese is permitted only in AI chat and in plan documents under `.omo/` (git-excluded). See C4.
- **Canonical strings — byte-exact, never retranslate:**
  - `A scalable build orchestrator for polyglot monorepos.`
  - `Adapter-based integration for heterogeneous build systems, environments, and package managers.`
  - `面向多语言 monorepo 的可扩展构建编排器。`
- **`PolyOrch`** (camel, Poly + Orch) for brand/titles; **`polyorch`** (lowercase) for CLI,
  package, and import names. Acronym **PBOS**.
- **Authority is federated.** Each document answers for its own subject; `docs/whitepaper.md` is the frozen v1.0 record, not the arbiter of product facts. Every document must source its external facts -- see C2.
- **Unknowns are marked `TBD`** rather than guessed.
- **Relative links only** between docs (`./x.md`).

## ANTI-PATTERNS (THIS PROJECT)

- **Do not invent facts.** No version numbers, dates, benchmarks, API/trait names, or features
  absent from the whitepaper. Generation enforced this; keep enforcing it.
- **Do not reintroduce MediaServo / mediasoup / WebRTC content.** It was deliberately removed
  (see D1). `.agents/rules/*` must stay domain-neutral and `.agents/skills/*` must stay free of
  that removed domain — a gate checks both. Since the 2026-10-08 retirement (D31) the vendored
  set lives OUTSIDE the scanned surface (`docs/reference/xmake-skills/`), so no exception is
  needed; its provenance is recorded in `docs/reference/xmake-skills/XMAKE-ATTRIBUTION.md`.
- **Do not write forbidden literals into a directory a gate scans.** A check that scans a file
  which lists its own forbidden patterns self-matches. See PIT-1.
- **Do not treat `docs/derived/outline.md` milestones as agreed scope.** They are proposals.
- **Do not edit before confirmation.** The Execution Gate in
  `.agents/rules/common/development-workflow.md` is binding.

## COMMANDS

```bash
./polyorch.sh -h                 # front door: version/init/agents/mcp/check/ci/gate + forwarded tasks
bash scripts/check.sh --strict   # governance gates (single census: bash scripts/check.sh --list)
bash scripts/gate.sh             # C1-C6 conventions + product suites
bash tests/run.sh                # offline CMake case suite
python3 scripts/agents/agents-cli.py check   # generated-layer drift (repair: sync)
```

Executable C0-C9 checks live verbatim in `.agents/memorys/conventions.md`; do not duplicate
them here. `bash scripts/check.sh --list` is the single leg census.

## NOTES

- **macOS case-insensitive filesystem gotcha:** `.agents/rules/common/agents.md` is loaded by
  opencode as `AGENTS.md` for that directory. Renaming or moving it silently changes the
  instructions agents receive.
- **The git state has been misdescribed before — verify it, do not trust memory.** The repository
  now has an initial commit (`53daae9`, 2026-09-20), so `HEAD` exists and `git restore`/`git checkout
  work normally. Before that commit the index was already populated while `HEAD` did not exist, and
  the memory claimed the tree was "everything untracked" while 219 of 223 entries were staged — a
  claim that would have made `git clean -fd` look safe when it would have deleted the four
  genuinely-untracked files. Check `git log` and `git status` before any git recovery action.
- **Design-form blockers are resolved.** (1) The delivery form is the **CMake helper surface**
  (D16; D3 amended 2026-09-23 by user ruling: the Lua/Xmake-addon form is retired, not deferred).
  (2) Xmake is the **engine**, not an adapter — its dual role is settled in `docs/architecture.md`
  under `Superseded From The Whitepaper`.
- **`.agents/rules/` and `.agents/skills/` are ported toolchain, not project opinions.** Only
  `rules/common`, `rules/*` language sets, and the ported generic skills survived the port; 14 domain
  skills and 2 disguised-domain rules (`platform.md`, `docker.md`) were removed. The set later grew
  `doc-audit` (ported, see `decisions.md` D9) plus project-authored skills; `SKILL.md` 2a is the
  authoritative registry.
  Separately, 58 `xmake-*` / `xrepo-*` skills are a vendored third-party set pinned to an upstream
  commit — see `docs/reference/xmake-skills/XMAKE-ATTRIBUTION.md`. They are not part of the port,
  and since 2026-10-08 (D31) they are not loader-active either: reference corpus only.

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

- D57: latest decision (see [`.agents/memorys/decisions.md`](.agents/memorys/decisions.md) and [`.agents/memorys/decisions/INDEX.md`](.agents/memorys/decisions/INDEX.md))
- Corpus: 61 D entries (D1-D57); 1 verbatim chunks (D1-D51) + active tail D52-D57; full history via `.agents/memorys/decisions/INDEX.md`.
- Read on demand: `.agents/memorys/pitfalls.md`, `.agents/memorys/backlog.md`, full decisions history via chunks/INDEX only.
<!-- END:agents-memory -->
