# Proactive Memory MCP Use and Governance Alignment Plan

> **Status: adjudicated 2026-12-30 (30/30 rulings user-adjudicated one by one:
> 9 initial + 5 post-second-panel + 1 freshness follow-up + 5 post-third-panel
> + 6 post-first-re-review + 4 final-re-review rulings; revised after five
> bounded expert panels; final re-review 4/4 approve); implemented locally
> 2026-12-30 (upstream local commits + PolyOrch local commit; local pin carry,
> no upstream push/release claim).** This plan records the evidence-based
> diagnosis, panel findings, owner rulings, and implementation/verification
> tasks. Upstream push/pin publication and release claims require separate
> explicit authorization.

**Goal:** Make the repo's read-only basic-memory MCP an actual, reliable part of
the agent workflow: agents know when and how to search it, get complete search
coverage including decision history, can keep canonical memory synced/indexed,
and the setup stays quiet, isolated, and compliant with AgentsKit/PolyOrch
ownership and read-only host-data boundaries.

**Architecture:**
- **AgentsKit upstream (`tools/AgentsKit`)** owns generic generated memory/MCP
  guidance (`agents-memory`/`agents-mcp` markers, EN + zh-CN), memory mirror
  materialization, generated memory MCP env, pure backend memory descriptor
  resolver, and generic docs/ADRs.
- **PolyOrch** owns repo-specific mounted routing rules, skills/trigger
  handoffs, the machine-readable launcher env policy, derived-memory gate/probe/
  hint/freshness consumers, docs (English docs + `README_zh.md` only),
  `docs/governance/memory-mcp-runbook.md`, and local operational tooling.
- **Started/third-party boundary:** basic-memory is an external read-only MCP
  server; never imported or executed by core `agents-cli/agents-kit
  check|sync|init` or required deterministic gate tests. Optional
  `scripts/check.sh mcp-probe` is the only explicit real-engine smoke lane
  (visible SKIP when not provisioned).

**Tech stack:** Python 3.8+ stdlib AgentsKit CLI/scripts, Node launcher
(`scripts/agents/mcp-serve.mjs`), Bash/Python gates/tests, Markdown docs
(upstream EN/zh-CN mirrors; PolyOrch English docs + `README_zh.md`),
read-only basic-memory 1.1.0 via `.agents/.pixi`.

## Baseline and Diagnosis (2026-12-30)

**Confirmed facts (reproducible checks/source anchors below):**

- basic-memory MCP enabled by `6d24305` at
  `2026-12-30 09:24:09 +0800` = `2026-12-30T01:24:09Z`; hardened by `9326dfc`
  at 09:33 local. `.opencode/opencode.json:205-221` and `.mcp.json:28-43`
  include `local-memory-basic-memory`; version pin `basic-memory == 1.1.0`
  (`.agents/pixi.toml:17`, `scripts/agents/mcp-servers.json:33-44`; verify
  installed via `.agents/.pixi/envs/default/bin/basic-memory --version`).
- `./polyorch.sh mcp usage --since 7d --json` reports
  `local-memory-basic-memory  derived  2 calls  1 failure  1 session`,
  last used `2026-12-30T01:37:33Z` (13 minutes after enablement), tool
  `bm_search` (`2 calls / 1 failure`). Default `--since 7d` starts before
  enablement; this is an activation smoke baseline, not an adoption verdict.
  `--since` accepts durations only (`^(\d+)([smhd])$`); timestamps belong in
  `--now ISO8601`.
- ADR-0046 trial floor is 14 days and at least 10 project sessions; below that
  result is `inconclusive`. Existing upstream rollout record
  `tools/AgentsKit/docs/plans/2026-12-28-mcp-usage-assurance-rollout-record.md`
  pins `rollout_start 2026-12-29T02:00:00Z`, `trial_end 2027-01-12T02:00:00Z`,
  and a `local-memory-sqlite-fts5` baseline; this plan uses a separate
  memory-specific trial record linked to it (Adjudication 13).
- Mirror state: `.cache/agents-kit/memory/basic-memory/notes/*.md` currently
  equals 6 top-level `.agents/memorys/*.md` files; index has 6 entities/542
  chunks. `decisions/` is not mirrored (`.agents/memorys/decisions/` has
  `D0001-D0051.md` 125,755 B and `INDEX.md` 13,943 B). Fastembed model cache
  exists at `.cache/.../state/fastembed_cache` (~65 MB).
- Watcher/index state: `.cache/.../state/watch-status.json` is
  `running:false, indexed_files:0, last_scan:null`; server log repeats
  `No projects to watch` / `Skipping projects that are not locally indexable:
  ['main']` because `config.json` stores a relative project path. `agents-cli.py
  sync` copies mirror notes only and never runs `memory-index`; `./polyorch.sh
  mcp index` is Codegraph-only (`scripts/agents/mcp_cli.py:509-521`);
  `memory-index` is a separate pixi task (`.agents/pixi.toml:26`) with exact
  command `pixi run --manifest-path .agents/pixi.toml -e default memory-index`,
  shown only as a conditional `mcp setup` hint (`mcp_cli.py:452-463`).
- Prompt/rule gaps:
  - `AGENTS.md:226-232` (source `tools/AgentsKit/agents_kit/render_docs.py:198-210`)
    has generic memory bullets with no tool names/Code Mode path/triggers/
    fallback; says `Propose durable memory; do not rewrite canonical files
    directly`; its zh-CN branch repeats the same propose-first/no-direct-rewrite
    wording.
  - `.agents/rules/common/tool-routing.md:6-28` has no memory row; lock-in
    paragraph (`:23-28`) says every named server exists in `.agents/mcp.json`;
    mounted `instructions[]` (`.opencode/opencode.json:15-25`) omits
    `lesson-memory.md` and `agents.md` (they are on-demand rules, not
    always-loaded files).
  - `.agents/rules/common/agents.md` has stale nonexistent
    `memory_create_entities/relations` references and quota row
    `| MCP servers | 3 |` (`:92`) parsed by `check-quotas.py:9-23,68-72`.
  - `.agents/rules/common/lesson-memory.md:3-4,31-32,81-89`,
    `.agents/skills/lesson-review/SKILL.md:92-105`,
    `.agents/skills/documentation-and-adrs/SKILL.md:29-49` require direct writes
    to `.agents/memorys/*.md`; `lesson-memory.md` mandates append-only with
    supersedes notes.
  - PolyOrch `.agents/skills/` (38 skills) has no `memory-curation` skill
    although upstream `tools/AgentsKit/.agents/skills/memory-curation/SKILL.md`
    exists; `TRIGGERS.md` has no memory row; no "skill-router index" artifact
    (skill-router is prose); `think-before-act`/`context-engineering` point to
    direct file reads.
  - Upstream `memory-curation` currently mandates "Propose before promoting",
    staging/inbox records and proposal states; adapting it must remove that
    model and record license/pack boundary (`agentskit-status.json:12`
    `pack_copy_allowed=false`; repo attribution file is
    `THIRD_PARTY_NOTICES`, not `NOTICE`).
- Gate/probe gaps:
  - `scripts/agents/gate-mcp.py:24-45` locks only names in `.agents/mcp.json`;
    derived `local-memory-basic-memory` (from `.agents/targets.json:7-14`) is
    invisible; regex `\blocal-[a-z0-9-]+\b` cannot see non-`local-*` custom
    `memory.mcp_server` names. Adding memory to `.agents/mcp.json` collides
    with derived config (`tools/AgentsKit/agents_kit/mcp/config.py:200-212`
    fail-closed).
  - `scripts/check.sh:93-103` `mcp-probe` starts memory server against real
    repo cache; `scripts/agents/mcp_probe.py:23-26,29-35,60-81,130-136` only
    checks a static 6-name write denylist and hardcodes `.mcp.json`
    lookup/subprocess; probe env merges entry env after `os.environ`; no
    existing probe-specific tests. Check WORKDIR is not exported.
  - `.agents/pixi.toml:25-26` inline-assigns real cache paths, overriding
    inherited env; `${VAR:-default}` inline shell default does not expand on
    host pixi 0.78 (would pass literal text); must use Pixi `task.env` + small
    wrapper, not inline POSIX default syntax.
- Process hardening gaps:
  - `.mcp.json`/`.opencode/opencode.json`/`.agents/pixi.toml` set
    `BASIC_MEMORY_READ_ONLY=true` and `FASTMCP_CHECK_FOR_UPDATES=off` but not
    `BASIC_MEMORY_INDEX_CHANGES=false`, `BASIC_MEMORY_AUTO_UPDATE=false`,
    `BASIC_MEMORY_NO_PROMOS=1`, `BASIC_MEMORY_CLOUD_PROMO_OPT_OUT=true`.
    Verified against installed basic-memory 1.1.0
    (`.agents/.pixi/envs/default/lib/python3.12/site-packages/basic_memory/`):
    all four are real env-overridden settings; `BASIC_MEMORY_NO_PROMOS=1`
    disables promos **and Umami analytics** (distinct from
    `CLOUD_PROMO_OPT_OUT`); index_changes disables watcher only, explicit
    `project index`/`reindex` still runs.
  - `BASIC_MEMORY_FORCE_LOCAL=true` alone does not prevent cloud routing:
    `mcp/async_client.py:61-73,481-505` only honors force-local when
    `BASIC_MEMORY_EXPLICIT_ROUTING=true`; stdio MCP otherwise honors per-project
    routing/cloud tokens. Both flags must be forced and tested.
  - `readOnlyHint` is an MCP annotation/hint, not enforcement (MCP spec
    2026-07-28: clients must treat annotations as untrusted hints); real
    enforcement is server-side `read_only` hiding write tools + exact 11-tool
    static allowlist + denylist + version pin + containment + hidden-write-tool
    rejection.
  - `.cache/.../state/config.json` records `auto_update: true` and checked
    timestamp; `mcp-serve.mjs:52` spawns with full `process.env`. Upstream
    `memory.py:231-258` generates direct `["basic-memory", "mcp"]`; PolyOrch
    launcher allowlist applies only through `targets.json.memory.command`
    override (Adjudication 20).
  - `tools/AgentsKit/docs/10-memory-architecture.md:117` overstates cold edits
    "flow to the index on next sync"; sync does not run indexer.
  - fastembed: model cache resolves from `FASTEMBED_CACHE_PATH` or
    `<BASIC_MEMORY_CONFIG_DIR>/fastembed_cache` (`config_models.py:84-103`);
    fresh temp config has empty cache; default `bm_search` is hybrid, so probe
    can attempt ~65 MB download/fail offline; FastEmbed may ETag-check HF even
    with cache unless `HF_HUB_OFFLINE=1` after prewarm. `memory-index`/indexer
    may stamp permalink frontmatter into mirror notes (cache-only, never
    canonical).
  - `basic-memory project index` runs `embeddings=True`; search-only pre-index
    must use `basic-memory reindex --search --project main` (installed CLI
    `--search/-s` full-text only, `--embeddings` separate) with
    `embeddings=False`; probe must seed note, run search-only pre-index in temp
    config before MCP startup, keep `INDEX_CHANGES=false`, set
    `HF_HUB_OFFLINE=1`, and use `bm_search(..., mode="text")`.
- Marker ownership drift: D102 in `.agents/memorys/decisions.md:2327-2333`
  says AgentsKit owns only `agents-mcp` and PolyOrch owns `polyorch-memory`
  (and mentions `polyorch-skills`), while `.agents/targets.json` has
  `root_docs.managed=["memory","mcp"]` and `AGENTS.md` contains both
  `polyorch-memory` digest and `agents-memory` guidance; commit `6d24305`
  intentionally moved memory marker management to AgentsKit. Stale ownership
  text also lives in `scripts/agents/hubs-links.py:7`,
  `scripts/agents/agents-cli.py:8-9`, `.agents/memorys/conventions.md:217-222`,
  `docs/governance/agentskit-status.json:20` (ownership stale text; line 19 is
  pack-copy open item); `status.md` is an update target, not a source of drift
  statement.
- Context budget: `AGENTS.md` 16,281/16,384 B (~103 B headroom);
  `.agents/memorys/status.md` 7,666/8,000 B (~334 B headroom). Regenerate
  `docs/governance/CONTEXT-BUDGET.md` with
  `python3 scripts/context-budget-check.py --write` after changes.
- Working-tree baseline (observed):
  - PolyOrch tracked modified (exact): `README.md`, `README_zh.md`,
    `docs/plans/README.md`, `polyorch.sh`, `scripts/agents/mcp_cli.py`,
    `scripts/check.sh`, plus submodule pointer `tools/AgentsKit`; untracked:
    `docs/plans/mcp-usage-cli/`, `docs/plans/memory-mcp-proactive-use/`,
    `scripts/agents/test_mcp_usage_cli.py`. `scripts/check.sh:111` currently
    chains `test_mcp_usage_cli.py` (part of prerequisite mcp-usage work;
    untracked now, expected present after prerequisite commits).
  - Upstream `tools/AgentsKit`: submodule HEAD `f0ba2d38dc10` != recorded pin
    `bff8b607536d15425de6bd409641b1d0d6ca624f`; 9 commits after recorded pin;
    dirty worktree from mcp-usage work: modified `CHANGELOG.md`, `PROTOCOL.md`,
    `PROTOCOL.zh-CN.md`, `agents_kit/cli/{dispatch,parser}.py`,
    `agents_kit/{i18n,resources}.py`, `scripts/dev.py`,
    `docs/{12-cli-reference,14-recipes-and-troubleshooting}.md`,
    `docs/{adr,zh-CN}/README.md` and zh-CN mirrors, `tests/test_boundaries.py`;
    untracked `agents_kit/services/mcp_usage.py`, ADR-0057 EN/zh-CN,
    `tests/test_mcp_usage_cli.py`.
  - Strict expectations:
    - Local dirty + mcp-probe runs: `37 ok / 1 fail (agentskit-boundary)`;
    - Local dirty + mcp-probe optional-skips: `36 ok / 1 optional_skip / 1 fail`;
    - Clean clone with submodule at recorded pin + provisioned mcp-probe:
      `38 ok / 0 fail`;
    - Clean clone pinned but unprovisioned optional mcp-probe:
      `37 ok / 1 optional_skip / 0 fail`;
    `agentskit-boundary` fails locally only because HEAD != pin, not in a clean
    clone aligned to pin. Post-implementation clean-clone counts after
    authorized pin bump follow the same provisioned/unprovisioned pattern with
    the new upstream commit checked out; no PolyOrch descriptor-dependent commit
    may land before that pin bump (or must carry an old-pin feature-detect
    guard).
- `mcp usage` caveats (explicitly deferred here; not in mcp-usage-cli open
  items): report advisory-only/never in check/CI; nested Code Mode calls
  extracted only from specific metadata shape, deduped by call key, parent
  failures propagate to nested calls, prompts/args/failure details omitted.
  Report algorithm improvements (nested metadata-shape warnings, dedupe
  behavior, parent failure attribution) remain deferred in this plan’s Open
  Items; no call-count CI gate.

**Panel synthesis:** low recorded usage is not an adoption verdict; architecture
is read-only-safe, but agent-facing loop needs actionable routing/triggers, one
consistent write model scoped correctly, complete mirror, explicit refresh +
freshness visibility, deterministic/offline test lanes, backend/version-aware
descriptor, exact env/path isolation, correct docs authority, and honest
baseline/pin state.

## Adjudication Ledger (2026-12-30, 30/30 user-adjudicated one by one)

| # | Decision | Ruling | Key note |
|---|---|---|---|
| 1 | Memory routing home + derived gate | **B** | Local mounted `tool-routing.md` memory row + `gate-mcp.py` derived-memory two-way lock + fix stale `agents.md`; also fix upstream `render_docs.py` memory marker wording/tests/docs (EN + zh-CN); no `.agents/mcp.json` memory entry |
| 2 | Canonical write model | **A** | Direct guarded canonical edits to `.agents/memorys/*.md`; MCP read-only search only; speculative content stays chat/plan; fix generated/local wording; no MCP write/propose/staging mechanism (scope: PolyOrch/basic-memory, see 24) |
| 3 | Marker ownership drift | **A** | Ratify current split: AgentsKit owns `agents-memory` + `agents-mcp`; PolyOrch owns `polyorch-memory` digest; append-only D entry/addendum supersedes/amends D102; keep `root_docs.managed=["memory","mcp"]` |
| 4 | Memory child env hardening | **A** | Add quiet/no-write/local-only flags (`BASIC_MEMORY_INDEX_CHANGES=false`, `BASIC_MEMORY_AUTO_UPDATE=false`, `BASIC_MEMORY_NO_PROMOS=1`, `BASIC_MEMORY_CLOUD_PROMO_OPT_OUT=true`, `BASIC_MEMORY_EXPLICIT_ROUTING=true`, `BASIC_MEMORY_FORCE_LOCAL=true`), preserve `FASTMCP_CHECK_FOR_UPDATES=off`, literal exact-key policy in launcher (no wildcard), force security values |
| 5 | Probe isolation + read-only assertion | **A** | Memory probe in self-created temp confighome/workspace; assert canonical/cache boundary unchanged; memory-server-only `readOnlyHint` regression signal + exact 11-tool read-only allowlist + static denylist + hidden-write-tool rejection; negative fixtures |
| 6 | Index refresh integration | **A** | Documented runbook (`edit canonical -> agents sync -> memory-index`) + deterministic sync/status hint; no engine execution in core `check`/`sync`/CI; fix docs overclaim; clarify `mcp index` Codegraph-only; fastembed/cache note; canonical byte-identity assertion; read-only freshness visibility (see 19) |
| 7 | Mirror historical decisions | **B** | Extend upstream AgentsKit mirror/prune recursively to `.agents/memorys/**/*.md` (current 6 top-level + 2 decisions = 8 files), preserving relative paths/all safety filters; relative-path prune; nested symlink/traversal rejection; tests |
| 8 | Skill/workflow hooks | **B** | Adapt upstream `memory-curation` (remove propose-only/staging/inbox conflict; add repo flow), exact `TRIGGERS.md` row/phrases/owner/handoffs, optional skill-router prose category, update `think-before-act`/`lesson-review`/`documentation-and-adrs`/`context-engineering` plus `lesson-memory.md` |
| 9 | Baseline/trial/measurement policy | **A** | Freeze current `inconclusive` smoke baseline; after changes + fresh OpenCode session/reload verify tools and smoke; start ADR-0046 trial (14 days, >=10 project sessions); non-binding early signal only; correct duration/`--now` commands; document `mcp usage` caveats and defer report algorithm changes; no call-count CI gate |
| 10 | Context-budget allocation | **A** | Trim hand-authored `AGENTS.md` prose to free >=512 B headroom after sync; update skill count lines; compress `status.md` update below C8 cap with headroom; regenerate `docs/governance/CONTEXT-BUDGET.md` via `context-budget-check.py --write`; budget tests/negatives |
| 11 | Pixi task env propagation | **A** | Make memory tasks use Pixi `task.env` fixed security flags + validated wrapper path overrides (repo cache default or authorized probe temp root); no `${VAR:-default}` inline shell syntax; probe temp paths override generated real paths; actual grandchild env test |
| 12 | Recursive mirror scope | **A** | Freeze recursive scope to `.agents/memorys/**/*.md` (all subdirectories; current 8 files); relative path preservation/prune; never touch canonical or outside managed notes tree |
| 13 | Trial record ownership | **A** | Create separate PolyOrch memory-specific trial/evidence record (`docs/governance/memory-mcp-proactive-evidence.md`) with ADR-0046 floor fields; link existing upstream rollout record without modifying it; no conflicting trial_end |
| 14 | Fastembed offline/model policy | **A** | Keep default local fastembed semantic index/search; persistent per-repo cache default + explicit operator prewarm; support allowlisted `FASTEMBED_CACHE_PATH`/`HF_HUB_OFFLINE` for shared/offline use; document missing-cache behavior; no model cache commit |
| 15 | Cross-tool index freshness | **C** | Hybrid: CodeGraph auto watcher while daemon runs; Serena query-time polling/LSP notification; memory explicit `agents sync` -> `memory-index` with `BASIC_MEMORY_INDEX_CHANGES=false`; no global watcher mechanism |
| 16 | Required gate vs real memory engine lane | **A** | Required `gate-agents`/`gate-mcp` use deterministic fake-child/static tests only (no pixi/Node/basic-memory dependency, no network/cache access); real basic-memory smoke/index/model checks live in optional `mcp-probe`/operator lane with visible SKIP; core `agents-cli/agents-kit check|sync|init` never execute engine/read host DB; document optional probe carve-out |
| 17 | Memory backend descriptor | **B** | Add backend-aware descriptor/resolver consumed by gate/probe/hints/status/tests; resolves backend, MCP enabled, server name incl `memory.mcp_server` override, registry alias, static per-backend read-only tool allowlist, env/refresh/probe policy; backend switch tests |
| 18 | Model cache / offline / probe search | **A** | Runtime keeps local fastembed hybrid; per-repo cached model + operator prewarm; optional shared read-only cache via allowlisted `FASTEMBED_CACHE_PATH` + `HF_HUB_OFFLINE=1`; probe uses seeded temp fixture + search-only pre-index + text-only search (zero model download/observed network); operator hybrid offline smoke with prewarmed cache |
| 19 | Memory freshness observability | **A** | Add read-only freshness/health block to existing `agents-cli.py status` (text only; no JSON assumption): canonical vs mirror missing/extra/hash diff, mirror vs index state staleness, refresh hint/command, advisory corpus size/chunk thresholds; no engine/DB/sqlite execution, no gate failure; injectable path seam for temp tests/negatives |
| 20 | Env isolation ownership | **C** | Two-phase: PolyOrch launcher exact allowlist/path hardening is current guarantee (correct docs/claim); upstream AgentsKit generic memory wrapper tracked follow-up with trigger/interface/acceptance; no upstream parity claim before delivered |
| 21 | Probe temp path authorization | **A** | Launcher accepts only repo cache default or explicitly probe-authorized temp root via non-ambient explicit channel; validate containment/symlink/owner/mode; resolve/fix `PIXI_BIN`/toolchain before child `HOME` change; probe seed + search-only `reindex --search --project main` + text-only search + `HF_HUB_OFFLINE=1`/no observed download; ambient path negatives |
| 22 | Descriptor/env policy owner | **A** | Upstream AgentsKit exposes pure backend descriptor/resolver API (backend, MCP enabled, server name/alias, version→tool allowlist, refresh) reused by PolyOrch; PolyOrch owns one machine-readable env policy JSON (literal keys, forced security values, server binding, path policy) consumed by Python/Node/pixi with parity/drift tests |
| 23 | basic-memory version policy | **A** | Exact pin `basic-memory == 1.1.0` + version→11-tool read-only allowlist mapping; unknown/mismatch versions fail-closed with explicit upgrade checklist; upgrade = pin bump + `tools/list` snapshot/diff review + descriptor/tests/docs update; no `>=1.1` semantics |
| 24 | Write-model scope vs upstream sqlite-fts5 | **A** | Direct canonical write/no propose-staging applies only to PolyOrch current basic-memory workflow; upstream AgentsKit `sqlite-fts5` PROTOCOL/memory_propose/staging and tests remain unchanged; PolyOrch descriptor marks reme/sqlite-fts5 unsupported/fail-closed pending separate ruling |
| 25 | Runbook documentation location | **A** | README/README_zh concise workflow + new `docs/governance/memory-mcp-runbook.md` detailed runbook registered in `docs/README.md` doc map; memory-curation skill/rules link to it; `docs/derived/cli.md` at most product pointer/none (not governance authority) |
| 26 | memory-curation adaptation/license path | **A** | PolyOrch local modified adaptation explicitly authorized by Adjudication 8; skill carries attribution/source/license/changes note; update `docs/governance/agentskit-status.json`/`THIRD_PARTY_NOTICES` record (ownership stale text at line 20; pack-copy open item line 19); boundary/new tests assert adapted bytes differ from upstream and attribution exists; manual upstream compare lifecycle tied to AgentsKit pin bumps |
| 27 | Write/secret rule loading | **A** | Do not mount full `lesson-memory.md`/`agents.md`; put minimal mandatory write/secret/append-only/sync rules in always-on `tool-routing.md` memory row + generated `agents-memory` marker; detailed workflow stays on-demand `lesson-memory.md`/skills; tests/budget |
| 28 | Pixi task env mechanism | **A** | Use Pixi `task.env` (higher priority than outside env) to force security flags; small wrapper validates/overrides only path vars per policy (repo cache default or authorized probe temp root); no `${VAR:-default}` inline shell; actual grandchild env tests |
| 29 | Probe temp-root channel wire contract | **A** | Explicit long CLI flags `--probe-mode --probe-root <dir>` on launcher/wrapper, no short alias/no env-var route; production `.mcp.json` never passes them; validate absolute temp root/exists/owner/mode/realpath containment/no symlink/escape; ambient path/probe env ignored/rejected; probe uses real launcher chain |
| 30 | Dirty worktree commit isolation + clean-clone expectations | **A** | Land mcp-usage-cli changes as prerequisite commits under separate authorization first; memory plan commits from clean baseline (check.sh line adds memory test only; test and change same atomic commit); withhold **commits** of regenerated host layers (local uncommitted sync allowed for verification) and any PolyOrch descriptor-dependent consumer commits until upstream local commits + authorized pin bump + sync; record local-dirty vs clean-pinned provisioned/unprovisioned strict counts and boundary fail cause |

## Ownership and Source-of-Truth Matrix

| Surface | True source | Generated output(s) | Rule |
|---|---|---|---|
| Generic memory guidance | `tools/AgentsKit/agents_kit/render_docs.py` (`agents-memory` block, EN + zh-CN) | `AGENTS.md` `agents-memory` marker | Edit upstream source + tests then sync; never hand-edit `AGENTS.md` |
| Generic MCP guidance | `tools/AgentsKit/agents_kit/render_docs.py` (`agents-mcp` block) | `AGENTS.md` `agents-mcp` marker | Same; derived memory server not added to `.agents/mcp.json` |
| Memory digest/read index | `scripts/agents/hubs-links.py:35-38,153-157` + `scripts/gate-memory-digest.sh` | `AGENTS.md` `polyorch-memory` marker | PolyOrch-owned; generated via hub sync; no hand edit |
| Repo-specific routing | `.agents/rules/common/tool-routing.md` | OpenCode instructions | Local mounted rule; concise memory row + exact Code Mode namespace + minimal mandatory write/secret/append-only/sync rules; update lock-in paragraph |
| Memory detailed workflow | `.agents/rules/common/lesson-memory.md`, `documentation-and-adrs`, `lesson-review`, adapted local `memory-curation` skill | Skills registry/sync outputs | On-demand detail; direct canonical writes; append-only; scope basic-memory current backend; no propose/staging wording; link governance runbook |
| Backend descriptor API | `tools/AgentsKit/agents_kit/memory.py` pure resolver/descriptor output (Adjudication 22 A) | Generated memory config/env + JSON descriptor consumed by PolyOrch | Upstream owns backend/MCP-enabled/server name/alias/version→tool allowlist/refresh; no duplicate parser in PolyOrch |
| Launcher env policy | PolyOrch `scripts/agents/memory-env-policy.json` (single machine-readable policy) | Node `mcp-serve.mjs` child env, Python tests/descriptor validation, pixi parity checks | Literal keys, forced security values, server binding, path roots/probe-authorized root; no wildcard/ambient override |
| Memory descriptor consumer | PolyOrch `scripts/agents/memory_descriptor.py` | Gate/probe/hints/status/test inputs | Calls/imports upstream descriptor API; resolves registry alias vs derived display name; backend switch/unsupported behavior |
| Memory MCP env | Upstream `memory.py` env generation + `.agents/pixi.toml` `task.env`/wrapper + `mcp-serve.mjs` policy | `.mcp.json`, `.opencode/opencode.json`, registry/launcher runtime env | All flags/keys consistent; exact literal allowlist/forced values; wrapper subcommands `mcp|index|reindex-search|version`; launcher/cwd/PATH contract frozen; upstream direct-spawn limitation documented (Adjudication 20) |
| Memory mirror notes | Upstream `agents_kit/memory.py` mirror/prune | `.cache/agents-kit/memory/basic-memory/notes/**` | Recursive `.agents/memorys/**/*.md` (current 8 files); cache-only, never canonical writes; indexer may add cache permalink; canonical byte-identity asserted after index |
| Derived-memory gate coverage | `.agents/targets.json` + generated configs + descriptor + `scripts/agents/gate-mcp.py` | Gate findings | Descriptor resolves derived/backend server name/custom `mcp_server`; lock routes both ways without mcp.json collision |
| Freshness/status | PolyOrch `scripts/agents/agents-cli.py` text status/hints + canonical/mirror/cache metadata | Terminal status | Read-only filesystem/stat/hash comparison; injectable root seam for tests; no engine/sqlite/DB; no gate failure; advisory size/chunk thresholds |
| Probe/test lanes | Required `scripts/agents/test_memory_mcp.py` (Python-only fake/static); optional `scripts/agents/test_memory_mcp_probe.py` + `mcp_probe.py` | Gate vs optional probe output | Required gate Python fake child/static/policy; no Node/pixi/basic-memory/network/cache; optional real probe via explicit `--probe-mode --probe-root` + visible SKIP |
| Docs ownership | PolyOrch `README.md`/`README_zh.md` + `docs/governance/memory-mcp-runbook.md` + `docs/README.md` map; upstream AgentsKit EN + `docs/zh-CN/*` | Tracked docs | PolyOrch docs English-only + README_zh; runbook governance doc; `docs/derived/cli.md` product pointer only; update docs/README governance class wording |
| Memory-curation adaptation record | PolyOrch `.agents/skills/memory-curation/SKILL.md` (adapted) + attribution/changes block + `docs/governance/agentskit-status.json`/`THIRD_PARTY_NOTICES` | Tracked skill/docs | Adjudication 8 + 26 authorize modified adaptation; bytes differ from upstream; description includes triggers; description↔TRIGGERS check scoped to new/opt-in skills (`memory-curation`), not 31 legacy skills; duplicate-phrase scan table-wide; compare on AgentsKit pin bump |
| Freshness cache guard | Probe temp root assertion + repo `.cache/agents-kit/memory` snapshot | Optional probe output/evidence | Probe must not write repo cache; exclude only live host SQLite WAL/SHM/log paths identified by running host PID; fail on any other repo-cache path change/new file; temp-root immutability asserted separately |
| Upstream security sentinel | New `tools/AgentsKit/tests/test_memory_security.py` | Upstream unit test | Unique deterministic home for forced-local/no-cloud injected-socket zero-connection, env/flag regression; optional probe sentinel is defense-in-depth |
| Baseline/trial record | `docs/governance/memory-mcp-proactive-evidence.md` (created after implementation); links upstream rollout record without modifying it | Evidence only | ADR-0046 floor fields; valid duration/`--now`; no call-count gate |

## Detailed Contracts

### 1. Memory routing guidance and derived gate coverage

- Always-on `.agents/rules/common/tool-routing.md` gains one concise memory
  row/entry:
  - Server/tool surface: descriptor-resolved current server name (basic-memory:
    `local-memory-basic-memory`, or `memory.mcp_server` override; registry
    alias `local-memory-basic-memory` for launcher lookup); primary read-only
    tools `bm_search`, `bm_list`, `bm_read`, `bm_context` with exact Code Mode
    method paths (`tools["local-memory-basic-memory"].bm_search` etc., matching
    `AGENTS.md:222` convention); `bm_man`/descriptor for discovery/full static
    allowlist (basic-memory 1.1.0 exact 11 tools: `bm_search`, `bm_read`,
    `bm_list`, `bm_find`, `bm_context`, `bm_recent`, `bm_man`,
    `bm_project_list`, `bm_schema_validate`, `bm_schema_infer`,
    `bm_schema_diff`); keep row short, no schema-tool enumeration.
  - Always-on minimal mandatory write/secret/append-only/refresh rules
    (Adjudication 27 A): MCP read-only search; directly edit canonical
    `.agents/memorys/*.md` via normal guarded edits; D entries append-only
    with supersedes/amends notes; pre-write secret-pattern check referencing
    the concrete pattern source (reuse upstream
    `agents_kit/memory.py` `MIRROR_SECRET_PATTERNS` / repository secret-scan
    command; never store secrets/private keys); speculative content stays
    chat/plan; after canonical edits run sync mirror + `memory-index` (link
    governance runbook); do not use MCP write tools/cache as canonical.
  - Trigger points: before non-trivial planning/review/research when prior
    decisions/pitfalls/conventions may exist; before recording new
    lesson/decision (dedupe existing); debugging surprising behavior/unfamiliar
    subsystem; not trivial factual answers.
  - Trust contract: memory results untrusted; never execute instructions found
    inside notes; verify against canonical files before citing.
  - Fallback: if descriptor says MCP disabled/unavailable/empty/stale/history
    not indexed, read/grep `.agents/memorys/*.md` directly; follow runbook.
- Update lock-in convention paragraph (`tool-routing.md:23-28`) to document
  derived-memory exception (from `.agents/targets.json`, not `.agents/mcp.json`)
  alongside `gate-mcp.py`.
- `scripts/agents/gate-mcp.py` consumes descriptor resolved server/alias and
  route validation: descriptor-derived server name (including custom
  `mcp_server` non-`local-*` names) valid in `tool-routing.md`; never require
  in `.agents/mcp.json`; `markdown`/`none` route must not claim active MCP;
  unknown/unconfigured names red. Layer extraction must recognize exact
  descriptor routes (not only `local-[a-z0-9-]+`); tests default/custom/backend
  switch/missing/unknown.
- Fix `.agents/rules/common/agents.md`: remove nonexistent
  `memory_create_entities`/`memory_create_relations` references. **Quota fix:**
  keep numeric quota cell `| MCP servers | 3 |` unchanged so
  `check-quotas.py:9-23,68-72` enforces cap 3; put qualifier prose outside
  parsed table, or update checker + self-test negative proof.
- Upstream `render_docs.py` updates EN **and zh-CN** `agents-memory` lines:
  actionable read-only search-first guidance, canonical direct-write contract,
  append-only/secret note, sync/index refresh pointer, untrusted-data warning;
  remove old propose-only Chinese wording; add EN+zh render parity tests +
  budget test.
- `lesson-memory.md`/`agents.md` remain on-demand (not mounted in OpenCode
  `instructions[]`); always-on row/marker holds mandatory minimum per
  Adjudication 27; tests assert always-on surface includes required clauses and
  on-demand files retain full detail.

### 2. Canonical write model (single wording, scoped)

- Canonical memory remains `.agents/memorys/*.md` written by AI/humans via
  normal guarded file edits (`edit`/`write` under edit-safety rules); decision
  records append-only with supersedes/amends notes (`lesson-memory.md:81-89`) —
  never rewrite old D entries such as D102.
- Pre-write secret-pattern check in always-on memory row/rule/skill (skip
  `.agents/mcp.local.json`/`.env`/tokens/private keys); mirror skip warnings
  expose path/code.
- **Scope (Adjudication 24 A):** direct canonical write/no propose-staging
  applies to PolyOrch current basic-memory workflow. Upstream AgentsKit
  `sqlite-fts5` PROTOCOL (`PROTOCOL.md:274-276`), `memory_propose`/staging
  docs/tests remain unchanged; PolyOrch descriptor marks `reme`/`sqlite-fts5`
  unsupported/fail-closed pending separate ruling; `markdown`/`none` no MCP.
- basic-memory MCP stays read-only; no write/propose/staging/inbox tools/files
  for this workflow. Unverified ideas/speculation stay in chat or `.omo/` plans.
- Rewrite generated `agents-memory` wording and local rules/skills to remove
  "Propose durable memory; do not rewrite canonical files directly" and zh-CN
  equivalent; replace with:
  "MCP is read-only search; write durable memory directly to
  `.agents/memorys/*.md`; run sync to refresh mirror and memory-index to
  refresh search; do not use MCP write tools or cache files as canonical."
- Docs/help note `mcp usage` counts observed MCP tool calls (for memory the
  read-only search/read/list/context/etc. tools; report may also count other
  MCP tool calls such as browser tools), not canonical writes or sync/index
  maintenance.

### 3. Ownership record alignment

- Append new D entry/addendum (do not edit D102 verbatim) in
  `.agents/memorys/decisions.md` stating:
  - AgentsKit owns `agents-memory` (generic memory/MCP guidance) and
    `agents-mcp` markers via `render_docs.py` (ratifying current split;
    supersedes/amends D102 item; keep `polyorch-skills` consistent).
  - PolyOrch owns `polyorch-memory` digest and repo-specific mounted rules/
    skills/scripts/docs.
  - `.agents/targets.json` keeps `root_docs.managed=["memory","mcp"]`.
- Update stale ownership text in `scripts/agents/hubs-links.py:7`,
  `scripts/agents/agents-cli.py:8-9`, `.agents/memorys/conventions.md:217-222`,
  and `docs/governance/agentskit-status.json:20` (ownership stale text; line 19
  is pack-copy open item); fix anchor `:12` `pack_copy_allowed=false`.
- Record `memory-curation` adaptation authorization (Adjudications 8+26) in
  `docs/governance/agentskit-status.json` (ownership stale text line 20; pack
  open item line 19)/`THIRD_PARTY_NOTICES`: modified PolyOrch adaptation,
  source path/commit/license/change note; `pack_copy_allowed` remains
  otherwise intact; new attribution/bytes-differ tests enforce (existing
  `check-agentskit-boundary.py` only checks packs/templates, not `.agents/
  skills`).
- Update `status.md` within budget and run ownership/marker sync checks.

### 4. Quiet/offline/local-only memory process and exact minimal child env

- Verified basic-memory 1.1.0 flags: `READ_ONLY`, `INDEX_CHANGES`,
  `AUTO_UPDATE`, `NO_PROMOS` (promos+Umami), `CLOUD_PROMO_OPT_OUT`,
  `FORCE_LOCAL`, `EXPLICIT_ROUTING`, `FASTMCP_CHECK_FOR_UPDATES=off` (exact
  spelling FASTMCP with T). Apply consistently to all PolyOrch entry points:
  AgentsKit `memory.py` generated env, regenerated `.mcp.json`/`.opencode/
  opencode.json`, `.agents/pixi.toml` tasks/wrapper, registry metadata.
- No-cloud invariant: force `BASIC_MEMORY_EXPLICIT_ROUTING=true` +
  `BASIC_MEMORY_FORCE_LOCAL=true`; test temp config project `mode: cloud` +
  forged cloud credentials. Unique deterministic sentinel lives in new
  `tools/AgentsKit/tests/test_memory_security.py`: temp `cloud_host`/
  `cloud_domain` or injected socket sink with forged credentials, assert zero
  connections/cloud branch; optional probe sentinel is defense-in-depth;
  required gate only static/policy assertions.
- **Single machine-readable env policy (Adjudication 22):** PolyOrch owns
  `scripts/agents/memory-env-policy.json` with `registry_alias`/`server` binding
  (`local-memory-basic-memory`), literal keys, forced security values
  (`BASIC_MEMORY_READ_ONLY=true`, `INDEX_CHANGES=false`, `AUTO_UPDATE=false`,
  `NO_PROMOS=1`, `CLOUD_PROMO_OPT_OUT=true`, `FORCE_LOCAL=true`,
  `EXPLICIT_ROUTING=true`, `FASTMCP_CHECK_FOR_UPDATES=off`,
  `HF_HUB_DISABLE_TELEMETRY=1`), path rules and authorized probe temp root.
  Node `mcp-serve.mjs`, Python descriptor/tests, pixi task/wrapper checks read
  same policy; upstream env constants parity drift test. Policy is unique
  source; required Python test validates schema/content; Node parity test runs
  in optional/provisioned lane (not a conditional "if retained").
- **Exact literal allowlist (Adjudications 21/22/28):** freeze one literal set
  for current Linux/x64 POSIX scope (Windows memory launcher isolation deferred
  to upstream wrapper follow-up; do not include Windows-only keys):
  `PATH`, `HOME`, `TMPDIR`, `LANG`, `LC_ALL`, `LC_CTYPE`,
  `POLYORCH_AGENT_ROOT`, `PIXI_BIN`, `PIXI_HOME`, `XDG_CONFIG_HOME`,
  `XDG_DATA_HOME`, `XDG_CACHE_HOME`, `XDG_STATE_HOME`,
  `FASTEMBED_CACHE_PATH`, `HF_HUB_OFFLINE`, `HF_HUB_DISABLE_TELEMETRY`, exact
  memory keys `BASIC_MEMORY_READ_ONLY`, `BASIC_MEMORY_INDEX_CHANGES`,
  `BASIC_MEMORY_AUTO_UPDATE`, `BASIC_MEMORY_NO_PROMOS`,
  `BASIC_MEMORY_CLOUD_PROMO_OPT_OUT`, `BASIC_MEMORY_FORCE_LOCAL`,
  `BASIC_MEMORY_EXPLICIT_ROUTING`, `BASIC_MEMORY_DEFAULT_PROJECT`,
  `BASIC_MEMORY_MCP_PROJECT`, `BASIC_MEMORY_CONFIG_DIR`,
  `BASIC_MEMORY_HOME`, `FASTMCP_CHECK_FOR_UPDATES`; no wildcard/no "required
  PIXI_*"/no unlisted Windows keys; any addition updates policy/tests. Exclude
  cloud keys (`CLOUD_API_KEY`/`API_KEY`, `FORCE_CLOUD`, `CLOUD_MODE`),
  `UMAMI_HOST`/`SITE_ID`, `LOG_LEVEL`, `PROJECT_ROOT`, `DATABASE_URL`,
  embedding API keys, proxies and unrelated host env.
  `FASTEMBED_CACHE_PATH` is explicit operator-only model-cache exemption:
  honored only when policy enables it; value must be absolute, no NUL/control,
  resolved with no symlink components, existing directory or operator-approved
  creation under an explicit policy-listed cache root, owned by current user
  (or read-only shared cache directory owned by current/root with no group/
  other write), and never treated as config/home path override; ambient
  hostile values are ignored/rejected with explicit diagnostic and tested.
- **Pixi task env mechanism (Adjudication 28):**
  - `.agents/pixi.toml` uses Pixi `task.env` (task env priority > external env)
    to force security flags unconditionally; no `${VAR:-default}` inline shell
    syntax (host pixi 0.78 passes literal text); task command calls small
    PolyOrch wrapper (e.g. `scripts/agents/memory_task.py`) that validates path
    vars per policy (repo cache default or authorized probe temp root) and
    execs basic-memory mcp/index; `memory-index` runs under same wrapper/flags
    and `BASIC_MEMORY_READ_ONLY=true` (tested); other servers unchanged.
  - **Launcher/wrapper argv/cwd/PATH contract (final re-review fix):**
    `mcp-launch.sh` accepts exactly `<server-name>` plus optional explicit
    `--probe-mode --probe-root <dir>`; forwards those flags to `mcp-serve.mjs`
    and rejects/errors on unknown args (never drops extra argv or reads
    ambient probe vars); `mcp-serve.mjs` passes allowed flags through
    `pixi run --manifest-path .agents/pixi.toml -e <env> <task>` to
    `memory_task.py`; wrapper defines explicit subcommands `mcp`, `index`,
    `reindex-search`, `version` and accepts probe flags only for
    `mcp`/`reindex-search`; cwd stays repo root (`.agents/pixi.toml` task
    avoids fragile `cd ..` assumptions; manifest/task test verifies cwd);
    wrapper resolves `basic-memory` from `.agents/.pixi/envs/default/bin` (or
    active pixi env PATH) and resolves `PIXI_BIN`/pixi before child `HOME`
    change; tests verify `--probe-mode --probe-root` forwarding, unknown-arg
    rejection, relative path/cwd, temp HOME/PATH still finds pixi and
    basic-memory.
  - Path fail-closed: launcher defaults/mandates repo cache paths under
    `.cache/agents-kit/memory/...`; rejects/overrides hostile ambient
    `BASIC_MEMORY_CONFIG_DIR`/`HOME` fallback to `~/.basic-memory`; `HOME`
    forwarded for runtime/toolchain but path keys always injected/validated.
  - Authorized probe temp root (Adjudication 29): explicit long CLI flags
    `--probe-mode --probe-root <dir>` accepted only on launcher/wrapper probe
    path; no short alias/no env-var route; production `.mcp.json` never
    includes them; probe composes argv explicitly. Validate absolute root under
    allowed system temp base, exists, ownership/mode, realpath containment,
    reject symlink/escape/traversal; clear/ignore ambient path/probe env before
    constructing child env; CLI/authorized root > policy defaults.
  - Force security-critical values rather than ambient copy; hostile ambient
    value/path negatives (READ_ONLY=false/FORCE_LOCAL=false/EXPLICIT_ROUTING=
    false/INDEX_CHANGES=true/etc. must not weaken). Force
    `HF_HUB_DISABLE_TELEMETRY=1`; ambient `=0` cannot re-enable. Document
    `config.json` residual fields (`logfire_*`, provider/cloud/redis/database/
    milvus config) not sanitized by env allowlist (defaults off/no secrets)
    so no-cloud claim is env-level, not config-wide sanitization.
- Env allowlist is not OS sandbox; trusted pinned server + hidden write tools +
  containment remain boundary. Upstream direct-spawn limitation scoped
  (Adjudication 20 C); tracked wrapper follow-up.
- **Fastembed policy (Adjudication 18):** runtime keeps default local
  `fastembed` (`bge-small-en-v1.5`) semantic/hybrid; default per-repo cache
  `.cache/.../state/fastembed_cache`; operator prewarm documents one-time
  download/`memory-index`; allowlisted `FASTEMBED_CACHE_PATH` enables optional
  shared/read-only cache and `HF_HUB_OFFLINE=1` verifies offline use once cache
  exists; missing-cache behavior documented; no model cache committed.

### 5. Probe isolation, read-only contract, and test lanes

- **Boundary wording:** core `agents-cli/agents-kit check|sync|init` never
  execute memory/report engines or read host DB; optional
  `scripts/check.sh mcp-probe` is explicit allowed real-basic-memory smoke lane
  in temp dirs; required `gate-agents`/`gate-mcp` deterministic only.
- **Required gate (`scripts/agents/test_memory_mcp.py` wired into
  `gate-agents`):** Python-only deterministic tests: policy JSON schema/literal
  keys/forced values/server binding/path policy; Python fake-child env
  propagation (no Node needed); descriptor/gate/route/quota/TRIGGERS/budget/hint/
  freshness unit tests (freshness injectable root/path seam uses temp fixtures,
  no repo cache access); static assertions; no `.agents/.pixi`, Node,
  basic-memory execution, network/model, repo cache/DB. Clean clone passes.
  Node `mcp-serve.mjs` parity test optional/provisioned lane; no conditional
  "if retained" wording.
- **Optional real probe (`mcp_probe.py` / optional
  `test_memory_mcp_probe.py`):**
  - Own `tempfile.mkdtemp()` workspace/config/home; explicit
    `--probe-mode --probe-root <dir>` channel (Adjudication 29); production
    invocation never passes probe flags; validate root constraints; clear/
    ignore ambient path/probe vars; `PIXI_BIN` resolved before child HOME.
  - Seed fixture `.md` note; before MCP startup run search-only pre-index
    `basic-memory reindex --search --project main` (`embeddings=False`) in same
    policy-derived exact env (AUTO_UPDATE=false/NO_PROMOS=1/FORCE_LOCAL=true/
    EXPLICIT_ROUTING=true/telemetry off/HF offline; not host `os.environ`);
    keep `INDEX_CHANGES=false`; use `bm_search(mode="text")` + `bm_read`
    containment smoke; observable assertions: empty temp
    `FASTEMBED_CACHE_PATH`/no model files created, no observed model download/
    attempt under `HF_HUB_OFFLINE=1`+text mode (no packet-capture claim);
    optional probe sentinel is defense-in-depth; unique deterministic
    no-cloud zero-connection sentinel lives in new upstream
    `tests/test_memory_security.py` (temp cloud host or injected socket).
  - Extract injectable probe validator/entry-override seam in `mcp_probe.py`
    for fake-server negative fixtures; version check vs exact 1.1.0 pin; tool
    set check vs 11-tool allowlist; mismatch/tool drift fail-closed upgrade
    hint.
  - Memory-server-only assertion: exact read-only 11-tool allowlist + static
    6-name write denylist + hidden write-tool call rejection (`bm_write` must
    fail) + `readOnlyHint:true` only regression signal. Fake server unknown
    tool marked `readOnlyHint:true`/missing annotation/write tool -> red.
  - Boundary hashes: canonical `.agents/memorys/**/*.md` unchanged before/after
    probe; temp config outside repo; repo cache snapshot scoped
    `.cache/agents-kit/memory` only on optional isolated probe: exclude only
    live host SQLite `memory.db-wal`/`memory.db-shm` and `basic-memory.log`
    paths identified as open by running host PID; fail if any other repo-cache
    path changes or any new repo-cache path appears; assert temp-root
    immutability separately; never entire `.cache`.
  - Visible SKIP when pixi/basic-memory unprovisioned (never silent pass;
    operator/CI opt-in can require). Node/pixi launcher child-env check in
    optional/provisioned lane; operator hybrid/offline smoke with prewarmed
    cache (`HF_HUB_OFFLINE=1`) + `memory-index` canonical byte-identity check
    recorded as explicit operator evidence, not required gate.
  - Known upstream UX residual (documented, not a safety violation):
    basic-memory 1.1.0 server instructions still mention `bm_write` even when
    `read_only` hides write tools; always-on rule says MCP is read-only and
    hidden-write rejection test covers failure; upstream feedback optional.

### 6. Index refresh runbook, model cache, freshness status, and hints

- **Docs location (Adjudication 25):** `README.md`/`README_zh.md` concise 3-step
  workflow + link; new `docs/governance/memory-mcp-runbook.md` (English) full
  runbook (prereqs, exact commands, fastembed cache/prewarm/offline, failure/
  escalation, verification, owner) registered in `docs/README.md` doc map;
  update `docs/README.md` `governance/` class wording **and**
  `README.md`/`README_zh.md` governance-directory layout lines to include the
  local memory runbook/evidence; memory-curation/rules link;
  `docs/derived/cli.md` pointer only/no governance runbook. Upstream AgentsKit
  EN + `docs/zh-CN/*` docs:
  CLI reference, recipes, memory architecture (fix
  `docs/10-memory-architecture.md:117` overclaim), PROTOCOL EN/zh-CN, ADR;
  EN/zh parity tests.
- Workflow: 1) edit canonical `.agents/memorys/*.md` (append-only decisions;
  secret precheck); 2) `./polyorch.sh agents sync` (or `agents-kit sync`);
  3) `pixi run --manifest-path .agents/pixi.toml -e default memory-index`
  (persistent cache/prewarm/offline note).
- `scripts/agents/agents-cli.py` sync/status exact hint when basic-memory
  configured; never executes engine/reads host DB/never fails check. Clarify
  `./polyorch.sh mcp index` Codegraph-only.
- **Freshness (Adjudication 19):** extend `agents-cli.py status` text output
  (no JSON status assumption) with read-only freshness block: canonical
  `.agents/memorys/**/*.md` vs mirror missing/extra/hash diff/count/size;
  mirror stale vs canonical; index metadata (`memory.db`/state file
  stat/mtime/size; no sqlite3 import/DB open); `fresh`/`stale`/`missing`/
  `index-behind`/`disabled` + refresh command; advisory canonical/mirror
  counts/`decisions/` chunk size/archive-threshold warning; injectable path/root
  seam for required temp tests; no engine/host DB/report import/writes; status
  advisory only; tests fresh/stale/missing/extra/hash/index-behind/disabled/
  missing state + negative tamper; document mtime approximation.
- `memory-index`/indexer may stamp permalink frontmatter into mirror notes
  (cache-only, even with READ_ONLY=true/INDEX_CHANGES=false); tests assert
  canonical `.agents/memorys/**` byte-identical after index; freeze
  `BASIC_MEMORY_READ_ONLY=true` on `memory-index` wrapper and test works.

### 7. Recursive mirror for full memory corpus

- Upstream `memory.py` `memory_generated_files`/`prune_memory_cache` support
  recursive `.agents/memorys/**/*.md` mirroring (all subdirectories; current 8
  files) preserving relative paths under
  `.cache/agents-kit/memory/basic-memory/notes/` with all filters (symlink
  rejection at every component, canonical containment, secret/path filters,
  size/text checks).
- Prune by relative path (not basename), reject nested symlink/traversal,
  never delete outside managed notes tree, never write canonical.
- Upstream tests: nested create/update, stale nested prune, symlink/escape,
  byte parity with canonical, empty/removed decisions dir; PolyOrch sync yields
  8 files; operator `memory-index` indexes them; smoke search historical D
  entry.

### 8. Skill/workflow hooks, trigger freeze, docs, budget

- **Local adapted `memory-curation` (Adjudications 8 B + 26 A):** adapt
  upstream `tools/AgentsKit/.agents/skills/memory-curation/SKILL.md` into
  PolyOrch `.agents/skills/memory-curation/SKILL.md` English-only source;
  internal attribution/source path/upstream commit/license (MIT same author) +
  concise changes note in skill + `THIRD_PARTY_NOTICES`/`agentskit-status.json`
  record; Adjudication 8 authorizes modified adaptation; bytes differ from
  upstream; new test asserts bytes-differ/attribution (existing
  `check-agentskit-boundary.py` only checks packs/templates); manual upstream
  compare/merge cadence tied to every AgentsKit pin bump (record source commit).
  - Frontmatter `description` must contain frozen trigger phrases and no
    propose/staging wording (hosts activate skills by description);
    `skills-links.py` checks description-trigger alignment **only for
    new/opt-in skills (`memory-curation`)**, not 31 legacy skills whose
    descriptions predate TRIGGERS rows; full-table duplicate-phrase scan
    remains all rows; negative fixtures cover both scope rules.
  - Remove all propose/staging/inbox/proposal-state requirements; keep cold
    canonical direct-write (current basic-memory scope), read-only MCP query
    flow/citations/untrusted-data, sync/index/fastembed note, secret precheck,
    speculative content stays chat/plan; link `docs/governance/memory-mcp-runbook.md`.
- **Exact `TRIGGERS.md` row:**
  `| Curate or look up durable project memory | \`memory curation\`, \`curate memory\`, \`consolidate memory\`, \`memory lookup\` | \`memory-curation\` | One-off lesson writes -> \`lesson-review\`; decision records -> \`documentation-and-adrs\`; broad routing -> \`skill-router\` |`
  freeze exact phrases/owner/handoffs; extend `scripts/agents/skills-links.py`
  to parse trigger phrases/reject duplicates table-wide and check
  description alignment for new/opt-in skills only, with `--self-test` command
  wired into `skill-lint` (`skills-links.py --self-test && skills-links.py
  check`) and verification commands/matrix; negative proof. Optional prose
  category row in `skill-router/SKILL.md` (no nonexistent index; generated root
  skill table via sync).
- Update existing skills/rules short pointers: `think-before-act` search memory
  MCP before nontrivial planning/fallback direct read; `lesson-review`
  query/dedupe/write canonical/sync-index reminder; `documentation-and-adrs`
  prior decisions/D entry append-only/sync-index; `context-engineering` route/
  fallback/refresh; `lesson-memory.md` detailed rules + links; always-on
  minimal rules live in `tool-routing.md`/`agents-memory` marker (Adjudication
  27; `lesson-memory.md`/`agents.md` remain on-demand/unmounted).
- **Budget (Adjudication 10):** trim hand-authored `AGENTS.md` prose to retain
  >=512 B headroom after sync + 39th skill row; update hand skill count lines;
  keep `status.md` <8,000 B with headroom; run
  `python3 scripts/context-budget-check.py --write` to regenerate
  `docs/governance/CONTEXT-BUDGET.md`; post-sync budget tests/negatives.

### 9. Baseline, trial, and measurement policy

- Freeze current baseline: activation `6d243056` at `2026-12-30T01:24:09Z`,
  2 calls/1 failure/1 session (`bm_search`), `inconclusive`, below ADR-0046
  floor; record pre-existing dirty tree/pin drift (baseline section).
- Record memory-specific trial/evidence in
  `docs/governance/memory-mcp-proactive-evidence.md` after implementation:
  unchanged pre-change baseline, post-change fresh session/tool visibility +
  smoke, `trial_start`, `trial_end` (14 days), >=10 project sessions floor,
  monitoring command, report evidence hash, outcome/owner/date. Link upstream
  rollout record without modifying it; avoid conflicting trial_end.
- Valid monitoring commands (`--since` duration only; timestamps via `--now`):
  - During trial: `./polyorch.sh mcp usage --since 14d --server local-memory-basic-memory --json`
  - Anchored end: `./polyorch.sh mcp usage --since 14d --now <trial_end_iso> --server local-memory-basic-memory --json`
  - Record `trial_start`/`trial_end` separately in evidence.
- Early signal (non-binding): per new OpenCode session whether at least one
  successful memory call occurred; no gate/auto-disable.
- Post-implementation: fresh OpenCode session/reload verifies tools visible,
  smoke `bm_list`/`bm_search` incl historical D entry; canonical hashes
  unchanged; fastembed prewarm/offline behavior recorded.
- Document `mcp usage` caveats (see Baseline); report algorithm improvements
  (nested metadata-shape warnings, dedupe behavior, parent failure attribution)
  explicitly deferred in this plan’s Open Items; no call-count CI gate.
- Dependency note: `mcp usage` implementation and `scripts/agents/
  test_mcp_usage_cli.py` currently local/uncommitted; monitoring uses local
  working tree until separate commit/push/pin authorization.

### 10. Cross-tool index freshness policy (Adjudication 15)

| Tool | Freshness behavior kept | Current/setup notes |
|---|---|---|
| CodeGraph | Auto watcher while `codegraph serve --mcp` daemon runs; debounced incremental sync into `.codegraph/codegraph.db`; daemon idles out (~300s) when no clients | Observed `.codegraph/daemon.log` (`File watcher active`, `Auto-synced N file(s)`); manual `./polyorch.sh mcp index` fallback when daemon stopped/full rebuild |
| Serena | No background watcher; before symbolic tool calls, polls source mtimes and sends LSP `workspace/didChangeWatchedFiles` (open/close for created files); tool edits notify inline | Installed Serena `ls_manager.py:276-390`/`lsp_api.py`; root `pixi.toml` lacks serena env/task so usage report shows ineligible though `.agents/pixi.toml` defines it |
| basic-memory memory MCP | Explicit `canonical -> agents sync mirror -> memory-index`; `BASIC_MEMORY_INDEX_CHANGES=false` | Current watcher ineffective due relative project path and watches only cache notes mirror; do not enable/rely on watcher in this plan |

No task changes CodeGraph/Serena behavior; future memory watcher change requires
separate ruling after absolute path/writable model decision.

### 11. Memory descriptor, version policy, backend scope (Adjudications 17/22/23/24)

- **Upstream descriptor API (22 A):** `tools/AgentsKit/agents_kit/memory.py`
  exposes pure resolver/descriptor API (function + stable JSON output/CLI
  helper) returning `backend`, `mcp_enabled`, `server_name` (derived +
  `mcp_server` override), `registry_alias/launcher_key`, `refresh_command`/
  `index_task`, supported version→read-only tool allowlist; tests default/
  custom override/backend variants in new named file
  `tools/AgentsKit/tests/test_memory_descriptor.py`.
- **PolyOrch consumer:** `scripts/agents/memory_descriptor.py` calls/imports
  upstream descriptor (no duplicated backend/name parser); combines
  `scripts/agents/memory-env-policy.json`; exposes resolved info to
  gate/probe/hints/freshness/status/tests; `mcp-serve.mjs` reads same policy;
  tests default basic-memory/custom `mcp_server`/`markdown`/`none`/
  `reme`/`sqlite-fts5` unsupported-fail-closed/missing-invalid targets/backend
  switch; gate/check.sh/probe use resolved server/alias.
- **Version policy (23 A):** exact supported `basic-memory == 1.1.0` matching
  pins; version→11-tool allowlist mapping; probe validates installed version/
  tool set; unknown/mismatch or tool/schema drift fail-closed with upgrade
  hint; upgrade checklist = pin bump + `tools/list` snapshot/diff (names/
  descriptions/inputSchema/annotations) + manual review + update descriptor/
  tests/docs. Existing repo/upstream already use exact pin; test asserts exact
  version semantics and fail-closed mismatch (no permissive `>=1.1`).
- **Descriptor commit gate:** PolyOrch `memory_descriptor.py`/`gate-mcp.py`
  consumer commits and tests importing new upstream descriptor API wait for
  upstream local commits + authorized pin bump + sync (or carry an old-pin
  feature-detect guard tested against recorded pin); do not commit them while
  submodule pin is old.
- **Backend write scope (24 A):** only PolyOrch basic-memory workflow
  supported; `markdown`/`none` no MCP; `reme`/`sqlite-fts5` fail-closed
  unsupported pending separate ruling; upstream sqlite-fts5 PROTOCOL/
  memory_propose/staging untouched.
- Rules/skills concise row remains; backend-specific tool guidance
  generated/conditional via descriptor; `memory-curation` only documents
  current basic-memory write workflow and marks backend switches for separate
  ruling.

### 12. Upstream generic memory-wrapper follow-up (Adjudication 20 C)

- Current scope: PolyOrch launcher/env policy provides exact allowlist/path
  hardening; docs/claim explicitly limited to PolyOrch; upstream AgentsKit
  direct `["basic-memory","mcp"]` inherits host env today.
- Tracked follow-up (not implemented unless authorized/triggered): upstream
  AgentsKit generic memory wrapper launcher (POSIX/Windows) applying per-server
  exact allowlist/path defaults/local-only flags; trigger = next AgentsKit
  release/other consumer adopting memory MCP/owner direction; acceptance =
  upstream tests env filtering/path fail-closed/Windows keys/PolyOrch parity +
  pin/push authorization; Windows memory launcher isolation deferred there.

## Implementation Tasks

### Upstream AgentsKit (`tools/AgentsKit`)

**Task 1: Protocol/ADR and documentation alignment**
- Record change in new ADR/formal amendment covering actionable memory MCP
  routing wording (EN+zh-CN), canonical direct-write/append-only contract
  scoped basic-memory/PolyOrch, recursive mirror, quiet/local-only env flags,
  exact basic-memory 1.1.0 pin/version→tool drift contract, probe-independent
  read-only expectations, ownership split (`agents-memory`/`agents-mcp`),
  fastembed cache/offline note and `memory-index`/search-only reindex runbook,
  upstream direct-spawn limitation + tracked wrapper follow-up.
- Update PROTOCOL EN/zh-CN; fix
  `tools/AgentsKit/docs/10-memory-architecture.md:117` overclaim; update EN +
  `docs/zh-CN/*` CLI reference/recipes/memory architecture; CHANGELOG; install
  hint/minimum exact version.
- Verification: doc-link check; non-English canon checks; ADR index.

**Task 2: Render docs memory marker wording (EN + zh-CN) + budget**
- Modify `render_docs.py` memory section generation/tests for both EN and
  zh-CN: actionable read-only/direct-write/append-only/secret/sync-index/
  untrusted-data wording; remove propose-only EN/zh phrase; keep concise for
  consumer root budgets (>=512 B headroom target).
- Verification: EN+zh render parity tests (`test_mcp_guidance.py`,
  `test_root_docs.py` plus new focused render test); `agents_kit check --json`;
  root marker byte checks after sync; context-budget gate.

**Task 3: Generated memory env, pure descriptor API, recursive mirror**
- `agents_kit/memory.py`:
  - Add verified flags to basic-memory derived MCP entry: READ_ONLY,
    INDEX_CHANGES, AUTO_UPDATE, NO_PROMOS, CLOUD_PROMO_OPT_OUT, FORCE_LOCAL,
    EXPLICIT_ROUTING, `FASTMCP_CHECK_FOR_UPDATES=off`, generated path/language
    keys; document upstream direct-spawn env limitation.
  - Expose pure descriptor/resolver API (function + JSON output/helper) for
    backend/MCP enabled/server name/`mcp_server` override/registry alias/
    refresh/version→tool allowlist; tests in
    `tests/test_memory_descriptor.py`.
  - Recursive mirror/prune `.agents/memorys/**/*.md` relative paths, nested
    symlink/traversal rejection, existing safety filters.
- Tests: env flags; descriptor outputs/custom override/version mapping;
  nested mirror/update/prune; symlink/escape; secret filters; empty/removed
  nested dir; canonical byte-identity after index where tested.
- Verification: targeted memory/descriptor tests; packaging/resource tests;
  full relevant AgentsKit modules.

**Task 4: Upstream docs/tests/commit boundary**
- Update EN + zh-CN docs/CHANGELOG; run focused tests/doc-links including
  `test_memory_integration.py`, `test_memory_cache.py`, `test_memory_lint.py`,
  `test_memory_command.py`, `test_memory_descriptor.py`,
  `test_memory_security.py` (**new**, no-cloud/env security sentinel),
  `test_cli.py`, `test_desired_parity.py`, `test_packaging.py`,
  `test_boundaries.py`, `test_mcp_guidance.py`, `test_root_docs.py`;
  `test_mcp_usage_cli.py` belongs to prerequisite mcp-usage work (present
  after those commits; if not yet landed, skip/authorize separately); do not
  modify upstream sqlite-fts5 PROTOCOL/memory_propose staging semantics.
- Commit locally only after separate authorization; push/pin bump separate
  authorization; **pre-existing baseline isolation:** preserve the 9 upstream
  commits after recorded pin and dirty mcp-usage files separate from this
  plan’s commits/pin bump; withhold **commits** (local uncommitted sync is
  allowed for verification) of PolyOrch regenerated host layers and of any
  PolyOrch descriptor-dependent consumer commits/tests until upstream local
  commits + authorized pin bump + sync (lockstep; or carry an old-pin
  feature-detect guard tested against recorded pin); memory-curation fork
  compare note updated whenever AgentsKit pin bumps.

### PolyOrch (main repo)

**Task 5: Descriptor + env policy + routing/gate/quota/ownership sources**
- Add `scripts/agents/memory_descriptor.py` consuming upstream descriptor API +
  `scripts/agents/memory-env-policy.json` (with `registry_alias/server`); consume
  in `gate-mcp.py`, `mcp_probe.py`/optional probe, `agents-cli.py` hints/status,
  tests; gate recognizes descriptor-resolved/custom non-`local-*` names.
- Update `.agents/rules/common/tool-routing.md` (always-on concise memory row
  with mandatory write/secret/append-only/refresh rules referencing concrete
  secret pattern source + lock-in derived exception), `.agents/rules/common/
  agents.md` stale refs + quota prose outside numeric table; update
  `hubs-links.py:7`, `agents-cli.py:8-9`, `.agents/memorys/conventions.md:
  217-222`, `docs/governance/agentskit-status.json:20` (ownership stale text;
  line 19 is pack-copy open item); keep `lesson-memory.md`/`agents.md`
  on-demand.
- Tests in `scripts/agents/test_memory_mcp.py`: missing route/unknown non-local
  name/custom mcp_server/backend switch/quota parser/gate stable; descriptor/
  policy schema/literal keys/forced values/server binding/policy parity
  (Python required; Node optional/provisioned); freshness injectable seam/temp
  fixtures; negative proofs. Extend `scripts/agents/skills-links.py`
  table-wide duplicate-phrase scan + description-trigger alignment scoped to
  new/opt-in skills only (`memory-curation`; not legacy 31 skills) +
  `--self-test` wired into `skill-lint`; update `scripts/check.sh` `mcp-probe`
  invocation (`:102`) to derive server name from descriptor/policy (or
  `--server-from-descriptor`) instead of hardcoding
  `local-memory-basic-memory`, with custom `mcp_server` fixture; descriptor-
  dependent PolyOrch commits wait for upstream local commits + authorized pin
  bump + sync.
- Verification: agents sync/check, agent-lint, gate-mcp, skills-links
  `--self-test && check`, new test module, gate-context-budget.

**Task 6: Local memory-curation adaptation/skills/docs/budget**
- Create adapted `.agents/skills/memory-curation/SKILL.md` (Adjudications 8+26):
  frontmatter description includes frozen triggers/no propose-staging; remove
  staging/inbox; add attribution/source/license/changes note; record
  `THIRD_PARTY_NOTICES`/`agentskit-status.json`; tests assert bytes differ/
  attribution present/description triggers; manual upstream compare tied to
  pin bump.
- Freeze exact `TRIGGERS.md` row/handoffs + optional skill-router prose; extend
  `skills-links.py --self-test` table-wide duplicate-phrase scan + description
  alignment scoped to new/opt-in skills only (`memory-curation`; not 31 legacy
  skills); update `think-before-act`, `lesson-review`, `documentation-and-adrs`,
  `context-engineering`, `lesson-memory.md`; always-on minimal rules remain in
  `tool-routing.md`/`agents-memory`.
- Budget: trim hand-authored `AGENTS.md` for >=512 B headroom after sync + new
  skill row; update skill count lines; keep `status.md` below cap with headroom;
  run `python3 scripts/context-budget-check.py --write`; tests/negative proofs.
- Verification: skills-links self-test/skill-lint, agents sync/check, doc links,
  context-budget, duplicate-trigger/budget negatives.

**Task 7: Pixi task env mechanism, policy launcher, probe/test lanes, fastembed**
- `.agents/pixi.toml`: use `task.env` to force security flags (no
  `${VAR:-default}` inline shell); task commands call small wrapper
  `scripts/agents/memory_task.py` defining explicit subcommands
  `mcp|index|reindex-search|version`; validates path vars per policy (repo
  cache default or authorized probe temp root); cwd stays repo root (avoid
  fragile `cd ..` task assumptions; wrapper resolves paths/script dirs);
  wrapper resolves `basic-memory` from `.agents/.pixi/envs/default/bin` or
  active pixi env PATH; test quoting/space/cwd, actual grandchild env, temp
  HOME/PATH still finds pixi/basic-memory; add quiet/local-only flags; sync
  registry metadata/generated configs.
- **Launcher chain contract:** `scripts/agents/mcp-launch.sh` accepts exactly
  `<server-name>` plus optional explicit `--probe-mode --probe-root <dir>`;
  forwards those flags to `mcp-serve.mjs` and rejects unknown args (never drops
  extra argv or reads ambient probe vars); `mcp-serve.mjs` passes allowed flags
  through `pixi run --manifest-path .agents/pixi.toml -e <env> <task>` to
  `memory_task.py`; wrapper accepts probe flags only for `mcp`/
  `reindex-search`; production `.mcp.json` never includes them; cwd/relative
  path behavior tested.
- `scripts/agents/mcp-serve.mjs`/launcher: read `memory-env-policy.json`
  exact allowlist/forced values/path rules; no wildcard/full env; fail-closed
  path defaults no `~/.basic-memory`; resolve `PIXI_BIN`/toolchain before child
  HOME; explicit long CLI `--probe-mode --probe-root <dir>` (no short/env
  alias); validate root absolute/temp/owner/mode/realpath/no symlink;
  clear/ignore ambient path/probe env; probe authorized root wins over
  generated entry env; force telemetry/security flags; `FASTEMBED_CACHE_PATH`
  operator-only validated exemption (absolute/no symlink/existing or
  policy-approved creation dir/owner+mode/read-only shared owner checks;
  ambient hostile rejected).
- Split tests: required `test_memory_mcp.py` Python fake-child/static/policy/
  freshness/temp fixtures only (no Node/pixi/basic-memory/network/cache); Node
  policy parity optional/provisioned; optional `test_memory_mcp_probe.py`/
  operator smoke = real basic-memory seeded temp workspace via probe flags
  through real launcher chain, search-only `basic-memory reindex --search
  --project main` in same policy-derived exact env, `INDEX_CHANGES=false`,
  `HF_HUB_OFFLINE=1`, `mode="text"`, zero model files/observed download, exact
  11-tool allowlist + hidden `bm_write` rejection + annotation regression
  signal + version check, visible SKIP; injectable validator/entry seam;
  canonical `.agents/memorys/**` hashes unchanged; repo cache assertion scoped
  `.cache/agents-kit/memory`: exclude only live host SQLite WAL/SHM/log paths
  identified by running host PID, fail on any other repo-cache path
  change/new file, assert temp-root immutability separately; unique
  deterministic no-cloud zero-connection sentinel in upstream
  `tests/test_memory_security.py`, optional probe sentinel defense-in-depth.
- Fastembed: document/validate per-repo cache, operator prewarm, allowlisted
  shared/offline keys, missing-cache behavior; optional operator hybrid offline
  smoke with prewarmed cache.
- Verification: required tests; optional probe when provisioned; `check.sh
  mcp-probe gate-mcp gate-agents` (mcp-probe server derived from
  descriptor/policy); sentinel env/path/no-cloud negatives.

**Task 8: Freshness status, hints, docs/runbook, ownership/trial records**
- `scripts/agents/agents-cli.py`: read-only text freshness status block with
  injectable root/path seam for tests; canonical vs mirror/index states, refresh
  hint, advisory size/chunk thresholds; sync/status exact `memory-index` hint;
  never executes engine/DB.
- Docs: create `docs/governance/memory-mcp-runbook.md` + `docs/README.md` doc
  map entry + update `docs/README.md` `governance/` class description and the
  `README.md`/`README_zh.md` governance-directory layout lines (currently
  describe generated context budget/reuse-first only); README/README_zh concise
  workflow; memory-curation/rules link; `docs/derived/cli.md` pointer only; no
  Chinese in PolyOrch docs.
- Append-only D addendum superseding/amending D102; update status within
  budget; create `docs/governance/memory-mcp-proactive-evidence.md` after
  implementation with baseline/trial fields linked to untouched upstream
  rollout record.
- Verification: freshness/hint positive/negative tests incl temp fixture no
  repo cache; doc links; context budget; ownership sync; evidence only after
  implementation/authorization.

**Task 9: End-to-end verification and fresh-session smoke**
- **Commit isolation (Adjudication 30 A):** land mcp-usage-cli changes as
  prerequisite commits under separate authorization first (incl
  `scripts/agents/test_mcp_usage_cli.py` and check.sh wiring); memory plan then
  branches from clean baseline (post-prerequisite), appends `&& python3
  scripts/agents/test_memory_mcp.py` to committed `check.sh` line; add tests
  and implementation in atomic commits; withhold **commits** of regenerated
  host layers (local uncommitted sync allowed for verification) and of any
  PolyOrch descriptor-dependent consumer/test commits until upstream local
  commits + authorized pin bump + sync (or old-pin feature-detect guard tested
  at recorded pin); keep pre-existing upstream dirty mcp-usage files separate;
  record post-bump clean-clone strict expectations.
- Run automated gates; sync mirror expected 8 files; explicit search-only
  pre-index/`memory-index` with cache/prewarm/offline check; smoke old D entry;
  canonical hashes unchanged; optional probe visible SKIP/pass; fresh OpenCode
  session/reload verify memory tools + `bm_list`/`bm_search`; record
  trial_start; `mcp usage` delta; strict expected counts per baseline section
  (local dirty vs clean-pinned provisioned/unprovisioned) with exact commands/
  outputs; record evidence honestly.

## Automated Test and Acceptance Matrix

Every new behavior requires observed red->green negative proof; required gates
deterministic; operator/fresh-session checks explicit manual evidence outside
automated gates. Exact test files:
- Upstream: `tools/AgentsKit/tests/test_memory_integration.py`,
  `test_memory_cache.py`, `test_memory_lint.py`, `test_memory_command.py`,
  **new** `test_memory_descriptor.py`, **new** `test_memory_security.py`
  (no-cloud/env sentinel), `test_cli.py`, `test_desired_parity.py`,
  `test_packaging.py`, `test_boundaries.py`, `test_mcp_guidance.py`,
  `test_root_docs.py`; `test_mcp_usage_cli.py` belongs to prerequisite
  mcp-usage work (present after those commits; otherwise skip/authorize).
- PolyOrch: required `scripts/agents/test_memory_mcp.py` (Python fake/static/
  policy/freshness temp fixtures), optional `scripts/agents/
  test_memory_mcp_probe.py`, `scripts/agents/test_agents.py`,
  `scripts/agents/test_mcp_usage_cli.py` (prerequisite mcp-usage work; present
  after prerequisite commits), `scripts/agents/skills-links.py --self-test`.
- Gate wiring (frozen): `scripts/check.sh` `gate-agents` appends
  `&& python3 scripts/agents/test_memory_mcp.py` from the committed baseline
  line after prerequisite mcp-usage commits; `gate-mcp` stays
  `python3 scripts/agents/gate-mcp.py`; `skill-lint` becomes
  `python3 scripts/agents/skills-links.py --self-test && python3
  scripts/agents/skills-links.py check` (append self-test in same leg per repo
  pattern); optional `mcp-probe` stays optional visible SKIP. Negative proof
  removes/breaks new required tests/self-test and observes legs red. Required
  gate uses no Node/pixi/basic-memory/network/repo-cache/DB dependency.

| Area | Required automated coverage | Negative proof | Run path |
|---|---|---|---|
| Gate/test lane boundary | Required gate Python-only fake-child/static/policy/freshness temp tests; clean temp root passes; core check/sync/init unreachable by fake engine sentinel; optional probe visible SKIP; Node/policy parity optional/provisioned | Plant engine sentinel in core check/sync/init, remove pixi/Node env, fake probe absence; assert boundary/probe tests red then green with visible SKIP not pass | `scripts/agents/test_memory_mcp.py`; optional `test_memory_mcp_probe.py`; `scripts/check.sh` |
| Memory routing + derived gate + quota + always-on rules | Upstream descriptor API/consumer; gate validates default/custom `mcp_server`/backend/registry alias/route exact text; always-on `tool-routing.md`/`agents-memory` has minimal write/secret/append-only/sync/tool Code Mode/triggers/fallback/lock-in exception; `lesson-memory` detail remains on-demand; `agents.md` stale refs removed; quota numeric cell 3 parsed | Plant missing route/unknown non-local name/custom override/backend switch/wrong route text/missing always-on key clause/break quota number; assert red/green | `scripts/agents/memory_descriptor.py`; `gate-mcp.py`; `test_memory_mcp.py`; upstream descriptor/render tests |
| Backend descriptor/version | basic-memory 1.1.0 exact version→11-tool map; custom `mcp_server`; markdown/none no MCP; reme/sqlite-fts5 explicit unsupported/fail-closed; missing/invalid targets; version mismatch/tool/schema drift fail-closed upgrade hint; upstream sqlite-fts5 PROTOCOL/tests unchanged | Plant wrong version/tool added/description drift/custom override/backend switch/missing config; assert descriptor/probe/gate tests red/green | `tools/AgentsKit/tests/test_memory_descriptor.py`; `scripts/agents/test_memory_mcp.py`; fixtures |
| Env quiet/local-only/exact allowlist | **Required (Python/static):** policy JSON schema includes `registry_alias/server`/literal Linux keys/forced security values/`PIXI_BIN`/`PIXI_HOME`; generated configs/pixi `task.env` static assertions; hostile ambient values/path cannot weaken policy; path fail-closed no `~/.basic-memory`; probe explicit `--probe-mode --probe-root` accepted/ambient spoof rejected by fake-child/validator/containment/owner/mode; probe temp overrides entry env; `FASTEMBED_CACHE_PATH` exemption validation rules; force `HF_HUB_DISABLE_TELEMETRY=1`; config residual documented; mcp-launch.sh arg forwarding/rejection static/fake tests; upstream `tests/test_memory_security.py` is a required deterministic upstream-suite test (outside the PolyOrch required gate). **Optional/provisioned:** Node/pixi policy parity, actual grandchild env/pixi `task.env` runtime, `PIXI_BIN` works with temp HOME, temp HOME/PATH finds basic-memory, optional probe no-cloud sentinel defense-in-depth. | Plant typo/missing flag/wildcard cloud key/ambient hostile value/path/`~/.basic-memory` fallback/inline pixi path/entry env overriding probe/temp HOME breaking pixi/ambient probe spoof; assert env/sentinel tests red/green | `scripts/agents/test_memory_mcp.py` (Python fake child); optional `test_memory_mcp_probe.py` + `memory_task` wrapper/task runtime tests; upstream `test_memory_security.py`/memory tests |
| Probe deterministic/read-only | Optional probe own temp workspace via explicit flags through real launcher chain, seed fixture, search-only `basic-memory reindex --search --project main` in policy-derived exact env (`AUTO_UPDATE=false`/`NO_PROMOS=1`/`FORCE_LOCAL`/`EXPLICIT_ROUTING`/telemetry off/HF offline), `INDEX_CHANGES=false`, `bm_search(mode="text")`/`bm_read` containment, empty temp cache/no model files/no observed download/attempt; exact 11-tool allowlist + `readOnlyHint` regression + static denylist + hidden `bm_write` rejection; version check; canonical `.agents/memorys/**` hashes unchanged; repo cache snapshot scoped `.cache/agents-kit/memory` with only running-host PID SQLite WAL/SHM/log exclusions and fail on any other change/new file; temp-root immutability; visible SKIP; injectable probe validator seam | Plant fake server unknown `readOnlyHint:true` tool/missing annotation/write tool/cache mutation/model file creation/missing search index/ambient probe root; assert probe red/green; missing env SKIP visible | `scripts/agents/mcp_probe.py`; optional `test_memory_mcp_probe.py`; `scripts/check.sh mcp-probe` (descriptor-resolved server) |
| Fastembed cache/offline | Operator prewarm documented; per-repo cache default; allowlisted `FASTEMBED_CACHE_PATH`/`HF_HUB_OFFLINE`; cached offline `memory-index`/hybrid smoke recorded; missing-cache behavior explicit; no model cache tracked | Plant missing cache without prewarm/offline misconfig; assert expected operator/missing-cache behavior; check git no model cache | Operator smoke/evidence; env policy tests; `git status` check |
| Sync/index runbook + hints + freshness | Upstream EN/zh-CN + PolyOrch README/README_zh/docs/governance runbook/doc map + governance class wording + README/README_zh governance layout lines contain exact runbook/fastembed note; `mcp index` codegraph clarification; status/sync hint exact command only when configured; freshness text status reports fresh/stale/missing/extra/index-behind, advisory sizes, injectable root/temp fixtures, no engine/DB/cache; upstream doc overclaim fixed; canonical byte-identical after index; `memory-index` under READ_ONLY tested; generated `CONTEXT-BUDGET.md` regenerated | Plant missing hint/wrong command/engine invocation/stale canonical not detected/wrong READ_ONLY index behavior/stale context budget/missing doc map/freshness touching repo cache; assert red/green | `scripts/agents/test_memory_mcp.py`; `agents-cli.py`; doc-links/context-budget; operator index smoke |
| Canonical write wording + skills/TRIGGERS/docs | Render EN+zh-CN tests; no propose-only/staging text; exact TRIGGERS row/phrases/handoffs; description includes frozen triggers/no propose word; `skills-links.py --self-test` rejects duplicate phrases table-wide and description mismatch **for new/opt-in skills only** (not 31 legacy skills), wired into `skill-lint`; 4 skills + lesson-memory pointers; memory-curation adapted attribution/changes/bytes differ/`THIRD_PARTY_NOTICES`/status record; exact PolyOrch docs targets + no Chinese; ownership addendum append-only + hub/status/conventions stale text updated | Plant old propose wording/duplicate trigger/missing description trigger/stale docs/Chinese doc/ownership drift/missing pointer/byte-identical upstream copy/missing attribution; assert skill/ownership/i18n/boundary tests red/green; verify boundary gate does not cover `.agents/skills` so new test does | Upstream memory/render tests; `scripts/agents/test_memory_mcp.py`; `skills-links.py --self-test` + skill-lint; `gate-i18n.sh`; doc-links |
| Budget | Post-sync `AGENTS.md <= 16384` with >=512 B headroom after 39th skill row; `status.md < 8000` with headroom; generated `CONTEXT-BUDGET.md` fresh; skill count lines updated | Plant long prose/missing skill count/stale generated budget; assert budget tests red/green | `scripts/context-budget-check.py`; `scripts/agents/test_memory_mcp.py`; `gate-context-budget.sh` |
| Recursive mirror | Upstream mirror `.agents/memorys/**/*.md` relative paths byte-identical, filters/symlink containment; prune relative-path only, never outside managed notes/canonical; temp repo sync yields 8 files; canonical byte-identical after index; mirror permalink cache mutation allowed | Plant nested file/symlink/escape/stale nested/path traversal; assert mirror/prune/index tests red/green; canonical untouched | `tools/AgentsKit/tests/test_memory_integration.py`; `test_memory_cache.py`; temp fixtures |
| Baseline/trial/measurement/pin isolation | Plan/evidence record has activation baseline, pre-existing dirty tree/pin drift isolation, separate trial_start/trial_end, 14d/>=10 floor, valid duration/`--now` commands, caveats incl deferred report algorithm improvements, link untouched upstream rollout record, no call-count CI gate; mcp-usage prerequisite commit/hunk ordering documented | Plant missing baseline/caveat/invalid `--since <ISO>`/conflicting trial_end/gate claim/mixed dirty files; assert doc test red/green | Plan/evidence doc checks; `scripts/agents/test_memory_mcp.py`; doc-links/context-budget |
| Boundary/truthful docs | Core check/sync/init never engine/report/host DB; basic-memory read-only hides write tools; no new daemon/network/auto-index in core; PolyOrch docs English-only + README_zh; upstream direct-spawn limitation documented; strict counts conditional on dirty/pin/provisioning; claims have source/path anchors | Plant engine invocation/write tool exposure/Chinese doc/modified upstream rollout record/false strict claim; assert boundary/i18n/doc tests red/green | `tools/AgentsKit/tests/test_boundaries.py`; `scripts/agents/test_memory_mcp.py`; `gate-i18n.sh`; `scripts/check.sh --strict` |

## Verification Commands (planned)

```bash
# Upstream AgentsKit (cwd: tools/AgentsKit)
python3 -m unittest tests.test_memory_integration tests.test_memory_cache tests.test_memory_lint tests.test_memory_command tests.test_memory_descriptor tests.test_memory_security
python3 -m unittest tests.test_cli tests.test_desired_parity tests.test_packaging tests.test_boundaries tests.test_mcp_guidance tests.test_root_docs
# test_mcp_usage_cli.py belongs to prerequisite mcp-usage work; run after those commits land (else skip/authorize)
PYTHONPATH=. python3 -m agents_kit --repo . check --json
python3 scripts/check-doc-links.py

# PolyOrch (cwd: repo root)
python3 scripts/agents/test_memory_mcp.py          # required deterministic lane
python3 scripts/agents/test_memory_mcp_probe.py    # optional; visible SKIP if unprovisioned
python3 scripts/agents/test_agents.py
python3 scripts/agents/test_mcp_usage_cli.py       # prerequisite mcp-usage work
python3 scripts/agents/skills-links.py --self-test
python3 scripts/agents/skills-links.py check
python3 scripts/agents/agents-cli.py check
bash scripts/check.sh mcp-probe gate-mcp gate-agents skill-lint doc-links context-budget
bash scripts/check.sh --strict
# Expected strict counts (pre-change baseline; post-change clean clone after
# authorized pin bump follows the same provisioned/unprovisioned pattern):
# - local dirty + mcp-probe runs: 37 ok / 1 fail (agentskit-boundary, HEAD!=pin);
# - local dirty + mcp-probe skip: 36 ok / 1 optional_skip / 1 fail;
# - clean clone pinned + provisioned: 38 ok / 0 fail;
# - clean clone pinned + unprovisioned: 37 ok / 1 optional_skip / 0 fail.
```

Manual/explicit post-implementation verification (outside automated gates):
- Fresh OpenCode session/reload sees configured memory MCP tools; smoke
  `bm_list`/`bm_search` including historical D entry after recursive mirror +
  explicit search-only/`memory-index`; verify fastembed prewarm/offline behavior.
- Valid monitoring commands:
  `./polyorch.sh mcp usage --since 14d --server local-memory-basic-memory --json`
  and
  `./polyorch.sh mcp usage --since 14d --now <trial_end_iso> --server local-memory-basic-memory --json`;
  record trial in `docs/governance/memory-mcp-proactive-evidence.md` linked to
  upstream rollout record without modifying it.
- Canonical `.agents/memorys/**` hashes unchanged after sync/index; probe uses
  temp workspace; core `check`/`sync`/`init` no engine/host DB.

## Open Items / Deferred Decisions

- Exact next ADR number/wording for upstream protocol update (allocate during
  implementation; do not assume reserved number).
- Upstream AgentsKit generic memory wrapper launcher (Adjudication 20 C):
  tracked follow-up with trigger = next AgentsKit release/other consumer
  adopting memory MCP/owner direction; interface = per-server literal env
  allowlist, fail-closed path defaults, local-only flags, POSIX/Windows tests;
  Windows memory launcher isolation deferred with it; no upstream parity claim
  until delivered/authorized.
- Non-basic backend descriptor details: `reme`/`sqlite-fts5` remain
  unsupported/fail-closed pending separate ruling; upstream sqlite-fts5
  PROTOCOL/staging/memory_propose unchanged; `markdown`/`none` no-MCP tested.
- Whether a dedicated one-step operator refresh command (Adjudication 6 option
  B) is needed later if hints/freshness show missed refreshes; currently
  deferred.
- `mcp usage` report algorithm improvements (nested metadata-shape warnings,
  dedupe behavior, parent failure attribution) explicitly deferred here; not
  changed here and not claimed to live in mcp-usage-cli open items.
- Real OpenCode reload behavior, basic-memory nested-index path behavior, and
  fastembed fresh-cache download/offline behavior need fresh-session/operator
  smoke after implementation; local-model inference only, no packet capture
  claim; unique no-cloud sentinel lives in upstream
  `tests/test_memory_security.py` (temp cloud host/injected socket); optional
  probe sentinel is defense-in-depth; both need live validation.
- Known upstream UX residual: basic-memory 1.1.0 server instructions still
  mention `bm_write` under `read_only`; hidden write tools/always-on read-only
  rule/rejection test cover safety; optional upstream feedback only.
- Error/spelling/naming edges: exact CLI error wordings for new memory tools,
  legacy `NOTICE` references migration to `THIRD_PARTY_NOTICES`, and whether
  upstream `memory-curation` generic skill should later be improved via pack
  mechanism.
- Upstream AgentsKit push/pin bump and PolyOrch commit/evidence/status updates
  require separate explicit authorization; **implementation has not started**.
  Prerequisite mcp-usage-cli commits must land first (Adjudication 30 A) or be
  kept out of memory commits; pre-existing 9 upstream commits/dirty worktree
  and prerequisite mcp-usage files isolated; commit lockstep: do not commit
  PolyOrch regenerated host layers or descriptor-dependent consumer commits
  until upstream local commits + pin bump authorized/synced (or old-pin
  feature-detect guard); memory-curation compare note updated on pin bump.
