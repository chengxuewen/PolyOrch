# PROJECT KNOWLEDGE BASE

**Updated:** 2026-12-21

## OVERVIEW

PolyOrch — a scalable build orchestrator for polyglot monorepos, providing adapter-based
integration for heterogeneous build systems, environments, and package managers.
Target architecture (D56-D65): a standalone **Rust workspace CLI** (`polyorch`) driven by
closed static TOML (`polyorch.toml`): native tools/manifests stay authoritative; built-in
`copy`/`link` + minimal host fs primitives over an fd-relative confinement layer and an
embedded official Bellard QuickJS `2026-06-04` script runner live in one Rust binary; four
orthogonal extension faces compose independently; explicit typed `needs`/canonical artifact
handoff define cross-target edges; portable per-platform lock/local-state, honest locked/
frozen/probe-purity tiers, core-computed provenance/artifacts, versioned machine contracts/
diagnostics, plugin protocol/pinning, and phase gates 0a/0b/1a/1b/2a-1/2a-2/2b/2c/3 are
first-class.

Next-generation implementation **starts on branch `next`** as a direct replacement with
no compatibility layer (D61/R1, LR1). The old CMake product tree lives only on the old
line (maintenance-only until the v0.1.0 cutover plus the ruled 90-day window, LR2);
Xmake is reference corpus + package source only.

## STRUCTURE

```
PolyOrch/
├── README.md / README_zh.md / LICENSE / LICENSE-APACHE / LICENSE-MIT / THIRD_PARTY_NOTICES
├── .gitattributes / .gitignore / .gitmodules / .mcp.json
├── AGENTS.md      # agent knowledge base — loaded every turn
├── SKILL.md       # generated skills registry
├── CONSTRAINTS.md # generated constraints hub (from check.sh --list)
├── Cargo.toml / Cargo.lock / .polyorch-version / rust-toolchain.toml / rustfmt.toml / clippy.toml
├── bootstrap.sh / polyorch.sh   # contributor bootstrap + governance front door
├── CONTRIBUTING.md, SECURITY.md # DCO
├── benchmarks/    # baseline
├── package.json / package-lock.json
├── .github/       # CI workflows
├── .opencode/     # opencode config + generated agents/, lsp scripts
├── .omo/          # omo config; plans/session state git-excluded
├── crates/        # Rust workspace crates (config/core/lock/script/adapters/providers/cli)
├── schemas/       # versioned machine-contract schemas + diagnostic registry
├── vendor/        # vendored pinned third-party sources (quickjs/)
├── docs/          # README, frozen whitepaper.md, target architecture.md, tutorials.md
│   ├── derived/   # working product surface (adapters/cli/environment/outline/etc.)
│   ├── modules/   # target internals reference (contract/workflow/errors/tests/surfaces)
│   ├── reference/ # externally sourced profiles + xmake-skills/ vendored corpus
│   ├── governance/# generated CONTEXT-BUDGET + reuse-first projection
│   └── plans/     # governance plan + next-gen-orchestrator (WHITEPAPER/ARCHITECTURE/DESIGN/PLAN)
├── scripts/       # gate/CI scripts + scripts/agents/ governance + lib/ + hooks/
├── tools/         # tool submodules
│   └── AgentsKit/ # agent governance toolkit submodule (Gitee)
├── tests/         # contract/fixtures/negative/golden + quarantine.toml
└── .agents/
    ├── AGENTS.md  # governance subtree hub
    ├── memorys/   # status / conventions / decisions (+chunks) / pitfalls / backlog / history-archive
    ├── rules/     # common + on-demand + 13 language/domain packs (see rules/README.md)
    ├── skills/    # 38 project skills + TRIGGERS.md (generated registry below)
    ├── targets.json # host targets (schema 3)
    ├── agents/    # 6 role sources -> .opencode/agents/
    ├── teams/     # 3 teams (frontmatter)
    ├── templates/ # generated hub templates
    ├── mcp.json / mcp.local.json.example
    └── pixi.toml / pixi.lock  # governance toolchain env
```

## WHERE TO LOOK

| Task | Location | Notes |
|---|---|---|
| What PolyOrch is / product surface | `docs/derived/` | target working surface: adapters/providers, CLI/config, environment/platforms, outline |
| Target architecture + diagrams | `docs/architecture.md` | D56-D65 baseline; detailed contracts under `docs/plans/next-gen-orchestrator/` |
| Detailed contracts | `docs/plans/next-gen-orchestrator/DESIGN.md` | schemas, traits, protocol, CLI, tests, release, C2 evidence notes |
| Implementation plan/phases | `docs/plans/next-gen-orchestrator/PLAN.md` | Phase 0-3, acceptance, risks, open items |
| Decision rationale / adjudications | `docs/plans/next-gen-orchestrator/WHITEPAPER.md`, `.agents/memorys/decisions.md` | D56-D65 latest; frozen v1.0 record is `docs/whitepaper.md` |
| Target module reference | `docs/modules/00-overview.md` | contracts, workflow, error model, tests, planned surface inventory, third-party face |
| Current project state | `.agents/memorys/status.md` | current tree status vs target; verification records |
| Binding rules + runnable checks | `.agents/memorys/conventions.md` | C0-C10 executable checks |
| Known traps | `.agents/memorys/pitfalls.md` | |

## CONVENTIONS

Runnable checks live in `.agents/memorys/conventions.md`.

- **All artifacts are English** — docs, comments, memory, skill files, config comments,
  commits. Chinese only in AI chat, `.omo/` plan docs (git-excluded), `README_zh.md` (C4).
- **Canonical strings — byte-exact:** `A scalable build orchestrator for polyglot
  monorepos.` / `Adapter-based integration for heterogeneous build systems, environments,
  and package managers.` / `面向多语言 monorepo 的可扩展构建编排器。`
- **`PolyOrch`** (camel) for brand/titles; **`polyorch`** (lowercase) for CLI/package/
  import; acronym **PBOS**.
- **Authority is federated (C2):** frozen `docs/whitepaper.md` is historical; `docs/derived/`
  is product surface; `docs/architecture.md` + `docs/modules/` are target design baseline;
  `docs/plans/` holds tracked plans; external facts need primary sources or `TBD`.
- **Target boundaries (D56-D65):** closed static TOML + explicit typed `needs`/artifact
  refs/handoff only (no free-form metadata, provider fallback lists, matrix/condition/
  interpolation, auto cross-target inference, `[workspace] members`, singular `[target.*]`,
  untyped `deps`, target outputs); single-provider `env`/`deps`/`exec` bindings with
  `[platform_sets.*]` and `[plugins.<id>]`; host-first tools + Phase 2a-2 narrow managed
  store `pixi`/optional `uv`; pinned official QuickJS 2026-06-04 + minimal `polyorch.fs`
  host API (workspace read/write only declared outputs; no std/os/bytecode/shell/child-
  process/network) + single Rust `copy`/`link` registry; portable per-platform lock +
  local-state/provenance; readonly probe purity; honest locked/frozen tiers (no host
  hermetic claim); core-computed canonical tree digests/provenance/release guard; QuickJS
  update/fuzz/license notices owned; plugins explicit command/clean env/secrets + lock/
  local digest + four-face JSON-RPC fixtures; no task cache/CAS/Bundle/TUI/Web/IDE in v1;
  Linux x64 + Pixi v1, CI evidence before other platforms.
- **Unknowns are `TBD`** rather than guessed. **Relative links only** between docs (`./x.md`).

## ANTI-PATTERNS (THIS PROJECT)

- **Do not invent facts.** No unverified versions/dates/benchmarks/APIs/features; external
  claims need primary source or `TBD` (C2).
- **Do not reintroduce MediaServo / mediasoup / WebRTC content** (D1). Rules/skills remain
  domain-neutral; 58 vendored `xmake-*`/`xrepo-*` skills live outside scanned surface under
  `docs/reference/xmake-skills/` (D31, provenance `XMAKE-ATTRIBUTION.md`).
- **Do not write forbidden literals into a directory a gate scans** (PIT-1).
- **Do not treat roadmap summaries as shipped.** New-line implementation has not started;
  old CMake line maintenance-only.
- **Do not add forbidden v1 architecture:** no external orchestration interpreter/Boa, no
  duplicate copy/link implementations, no inferred cross-target edges, no TOML condition/
  expression language or free-form metadata, no implicit adapter discovery/mode/provider
  fallback, no v1 cache/CAS/Bundle/TUI, no old CMake compatibility API in new crates, no
  host `hermetic` claim/`--frozen` OS-network overclaim, no host paths/digests/output
  digests in lock, no configure execution in plan/dry-run; plugin contract/fixtures and
  0a/0b freeze gate required before external exposure.
- **Do not edit before confirmation.** Execution Gate in
  `.agents/rules/common/development-workflow.md` is binding.

## COMMANDS

```bash
./polyorch.sh -h                 # governance front door: agents/mcp/check/ci
bash scripts/check.sh --strict   # governance gates (single census: bash scripts/check.sh --list)
./bootstrap.sh                   # contributor bootstrap (new line, D65)
cargo test --workspace --locked  # Rust workspace tests
python3 scripts/agents/agents-cli.py check   # generated-layer drift (repair: sync)
```

Executable C0-C10 checks live verbatim in `.agents/memorys/conventions.md`; do not
duplicate them here. `bash scripts/check.sh --list` is the single leg census. Next-generation
Rust workspace commands (cargo fmt/clippy/test, schema/diagnostic gates) arrive with Phase 0/1.

## NOTES

- **macOS case-insensitive gotcha:** `.agents/rules/common/agents.md` loads as `AGENTS.md`
  for that directory; renaming/moving silently changes agent instructions.
- **Verify git state, not memory:** repo has initial commit; check `git log`/`git status`
  before recovery. Two lines share this repo: old CMake line maintenance-only (D16/D61);
  new line on branch `next` (direct replacement, no compat layer, v0.1.0 cutover with
  manual migration guide/archive).
- **Script/runtime (D62/S1, D64 #6/#7):** official Bellard QuickJS `2026-06-04` snapshot
  is the only v1 JS stack (static linked, isolated runner, limits 60 s/256 MiB/1 MiB/16 MiB,
  deterministic profile, workspace-only relative modules, read-only task context +
  declared-output writes, `polyorch.fs` + `.d.ts`, no std/os/bytecode/shell/child-process/
  network); runner is resource/fault isolation not OS sandbox; Boa rejected; Starlark
  backlog. Native tools/toolchains environment-provided (Pixi typed binding + explicit
  system; Phase 2a-2 managed store pixi/uv).
- **Phase gates (D64 #13):** 0a decisions/basis -> 0b schema/protocol freeze gate; 1a core
  slice -> 1b release/adoption (init/doctor/dependents/logs/cache-key descriptor/old-glibc
  smoke/benchmark baseline); 2a-1 protocol+four-face fixtures -> 2a-2 providers/store/
  parallel/attestations/SARIF+JUnit exporters; MCP then TUI then IDE; Phase 3 opt-in
  exported metrics + ruling.
- **Contributor bootstrap (D65):** new-line root `bootstrap.sh` only (v1 Linux x64):
  `-h`/`--help` zero side effects; A+ `CC` compile+link probe, interactive default-Y
  distro package install/`--install-compiler`, `--no-install-compiler`, invocation-scoped
  `--mirror cn`; reuse virtual env; commit `rust-toolchain.toml`/`Cargo.lock`/MSRV;
  no default Zig/Pixi/Nix; old governance bootstrap not carried; `init`/`doctor` are
  product commands; runtime `--frozen` unaffected.
- **`.agents/rules/` + `.agents/skills/` are ported toolchain, not project opinions**; see
  `SKILL.md` 2a registry; vendored xmake skills reference-only since D31.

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

- D71: latest decision (see [`.agents/memorys/decisions.md`](.agents/memorys/decisions.md) and [`.agents/memorys/decisions/INDEX.md`](.agents/memorys/decisions/INDEX.md))
- Corpus: 75 D entries (D1-D71); 1 verbatim chunks (D1-D51) + active tail D52-D71; full history via `.agents/memorys/decisions/INDEX.md`.
- Read on demand: `.agents/memorys/pitfalls.md`, `.agents/memorys/backlog.md`, full decisions history via chunks/INDEX only.
<!-- END:agents-memory -->
