# Memory MCP Proactive Use Evidence Record (2026-12-30)

> PolyOrch memory-specific trial/evidence record. Links to the untouched upstream
> ADR-0046 rollout record at
> `tools/AgentsKit/docs/plans/2026-12-28-mcp-usage-assurance-rollout-record.md`;
> no conflicting `trial_end` is written there. Advisory record only: no call-count CI
> gate and no automatic disable.

## Pre-change activation baseline (frozen)

- basic-memory enabled by `6d243056` at `2026-12-30T01:24:09Z`; hardened `9326dfc`.
- `./polyorch.sh mcp usage --since 7d --server local-memory-basic-memory --json`:
  2 calls / 1 failure / 1 session, last used `2026-12-30T01:37:33Z`, tool `bm_search`.
- ADR-0046 floor: 14 days and >=10 project sessions; baseline result is
  `inconclusive` (below floor), not an adoption verdict.
- Pre-existing working tree/pin state: prerequisite mcp-usage work landed locally in
  commit `bc96bab`; upstream AgentsKit had local commits after recorded pin
  `bff8b607536d`; implementation updated the submodule pin locally to a carry commit
  (`b980d85`) without pushing upstream. Boundary gate passes via the recorded
  user-approved carry policy when `pin_in_remote` is false; publishing the updated pin
  requires separate authorization.
- Mirror before: 6 top-level files, decisions/ not mirrored; index 6 entities/542 chunks;
  fastembed cache `.cache/.../state/fastembed_cache` (~65 MB) existed.

## Post-change verification (local, 2026-12-30)

- Required deterministic gate: `python3 scripts/agents/test_memory_mcp.py` -> 11 tests OK
  (policy schema/literal keys/forced values; descriptor default/custom/unsupported;
  derived memory gate custom/unknown/inactive/fail-closed; launcher probe flag forwarding
  and unknown-arg rejection via fake node; probe-root/ambient env isolation; FastEmbed
  path validation; probe tool drift/annotation/write negatives; freshness injectable
  temp-fixture states; always-on rules/quota/adapted skill attribution/bytes differ;
  generated config static parity/no inline default; real gate + quota parser).
- Optional real probe: `python3 scripts/agents/test_memory_mcp_probe.py` -> 2 tests OK
  (validator negative fixtures + real probe). Real launcher chain output:
  `PROBE OK: memory tools=11 allowlist exact, text search, hidden write rejected, temp
  root clean` using explicit `--probe-mode --probe-root <dir>` and isolated temp root.
- Upstream AgentsKit focused suite: `test_memory_integration`, `test_memory_cache`,
  `test_memory_lint`, `test_memory_command`, `test_memory_descriptor`,
  `test_memory_security`, `test_mcp_guidance`, `test_root_docs`, `test_desired_parity`,
  `test_packaging`, `test_boundaries` -> OK (skipped=2 environment skips); docs link check
  `checked_links=1488 files=435 checked_mirrors=84` OK; `agents-kit check --json` ok.
- Mirror/sync/index: `python3 scripts/agents/agents-cli.py sync` mirrored 8 files
  recursively relative paths (`notes/decisions/D0001-D0051.md`, `notes/decisions/INDEX.md`
  included); `HF_HUB_OFFLINE=1 pixi run --manifest-path .agents/pixi.toml -e default
  memory-index` indexed 8 observed files / 8 entities with cached FastEmbed; canonical
  `.agents/memorys/**/*.md` sha256 before/after identical (`canonical_unchanged`).
- Production launcher smoke: JSON-RPC initialize + `bm_search(query="D102 marker
  ownership", project="main", mode="text")` returned historical `decisions/INDEX.md` and
  `decisions.md` hits; fixed wrapper project env bug found during smoke (project keys must
  stay `main`, not be joined to repo root).
- Fresh-process production launcher smoke (2026-12-30): a newly spawned launcher process
  via `bash scripts/agents/mcp-launch.sh local-memory-basic-memory` initialized JSON-RPC,
  exposed the 11-tool surface, and `bm_search(query="D103 proactive memory", project="main",
  mode="text")` returned hits in `status.md`, `decisions/INDEX.md`, and `decisions.md`
  (`FRESH_PROBE_OK`). This proves the deployed launcher/env chain works in a fresh process.
- Host session note: the already-running OpenCode host server still returned
  `Project not found: '/home/ubuntu/Documents/PolyOrch/main'` when called from the current
  session (it was started before the wrapper project-env fix and holds the old env). Tool
  catalog refresh exposed the 11 memory tools but the host process itself must be fully
  restarted/reloaded by the operator to pick up the new launcher env; record that
  restart+sprint smoke when done. The fresh-process launcher smoke above already validates
  the fixed env and canonical D103 search.

## Trial

- `trial_start`: `2026-12-30` (implementation/verification date)
- `trial_end`: `2027-01-13` (14 days; ADR-0046 floor)
- Session floor: >=10 project sessions; below floor result remains `inconclusive`.
- Monitoring commands (valid duration; timestamp via `--now`):
  - `./polyorch.sh mcp usage --since 14d --server local-memory-basic-memory --json`
  - `./polyorch.sh mcp usage --since 14d --now <trial_end_iso> --server local-memory-basic-memory --json`
- Early signal (non-binding): per new OpenCode session whether at least one successful
  memory read-only tool call occurred; no gate/auto-disable.
- Outcome: pending (inconclusive until floor reached); report evidence hash/outcome to be
  recorded at trial end; owner PolyOrch maintainer.

## Strict gate expectations

- Pre-change local dirty baseline (recorded before prerequisite commits): local dirty +
  mcp-probe runs 37 ok / 1 fail (`agentskit-boundary` HEAD != pin); optional skip
  36 ok / 1 optional_skip / 1 fail.
- Clean clone at a published/fetchable pin: 38 ok with provisioned mcp-probe; 37 ok /
  1 optional_skip without provisioning.
- Current local tree after implementation: `bash scripts/check.sh --strict` ->
  `mode=strict ok=38 skip=0 optional_skip=0 fail=0` (all 38 legs including
  `agentskit-boundary` via carry policy and `mcp-probe` real memory probe). Local carry
  pin `b980d85` is not on origin/main; upstream push/pin publication remains separate.
- Deferred/open: upstream push + fetchable pin publication; real OpenCode restart/reload
  smoke; upstream generic memory wrapper launcher follow-up; report algorithm caveats in
  the memory plan Open Items.
