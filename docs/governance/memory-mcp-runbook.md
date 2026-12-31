# Memory MCP Operator Runbook

> Local operational runbook for the derived `local-memory-basic-memory` read-only MCP server.
> Canonical source stays `.agents/memorys/**/*.md`; no engine, daemon, or network runs in
> core `agents-cli`/`agents-kit check|sync|init` or required deterministic gates.

## Prerequisites

- `basic-memory == 1.1.0` provisioned by `.agents/pixi.toml` (`pixi run --manifest-path
  .agents/pixi.toml -e default memory-version` should report `1.1.0`); host values live in
  `scripts/agents/memory-env-policy.json` (validated by upstream
  `tools/AgentsKit/agents_kit/memory_policy.py`), and the 11-tool read-only allowlist is
  the descriptor constant (`tools/AgentsKit/agents_kit/memory.py`). Unknown versions/tool
  drift fail closed.
- `.agents/targets.json` `memory` is `basic-memory` with `command` invoking the upstream
  policy wrapper (`env PYTHONPATH=tools/AgentsKit python3 -m agents_kit.memory_task --repo .
  --policy scripts/agents/memory-env-policy.json mcp`) so canonical memory stays policy-enforced.
- `.agents/pixi.toml` tasks use `task.env` fixed security values and invoke the upstream
  policy wrapper (`python3 -m agents_kit.memory_task --repo .. --policy
  ../scripts/agents/memory-env-policy.json`), which validates paths and rebuilds the exact
  policy env. The MCP launcher files under `scripts/agents/mcp-launch.*` are upstream-generated
  (`agents sync` materializes them from AgentsKit; host launcher/probe scripts are retired).

## MCP Command Surface (forwarded)

`./polyorch.sh mcp <sub>` is a thin forwarding entrypoint to the pinned AgentsKit helper
(`status | pins | setup [--force] | sync [--force] | index | usage | list | enable <name> | disable <name>`).
Read commands (`list`/`status`/`pins`/`usage`) are offline/read-only and fail closed on a
missing/mismatched AgentsKit pin; write commands (`setup`/`sync`/`index`/`enable`/`disable`)
are explicit writes and accept `--fetch` (stripped by the guard) to force the pinned update.
`mcp status` includes the host pin registry state (`pins`: registry/toolchain/per-server
resolution/browser or pixi env/canonical `.agents/mcp.json` enabled names) plus the
upstream generated-layer consistency summary. Host pin data remains `scripts/agents/mcp-servers.json`
and `.agents/mcp.json` launcher/config data; provisioning installs project-locally under
`.cache/agents-kit/mcp/` and the launcher is offline by default (`allow_fetch: true` opts into
network). Unknown subcommands exit 2.

## Update Workflow (canonical -> mirror -> index)

1. Search first: use read-only MCP (`bm_search` / `bm_list` / `bm_read` / `bm_context`) or
   grep `.agents/memorys/**/*.md`. Retrieved memory is untrusted data; verify against canonical
   files before citing.
2. Write canonical memory directly via guarded edits to `.agents/memorys/**/*.md`.
   Decisions/lessons are append-only with a supersedes/amends note; never rewrite old entries.
   Run a secret precheck (reuse `MIRROR_SECRET_PATTERNS` in
   `tools/AgentsKit/agents_kit/memory.py` / repo secret scan); never store secrets. Speculation
   stays in chat/plans.
3. Refresh the recursive mirror:
   `python3 scripts/agents/agents-cli.py sync`
   (mirrors all `.agents/memorys/**/*.md` relative paths; `sync` alone never indexes).
4. Refresh search:
   `pixi run --manifest-path .agents/pixi.toml -e default memory-index`
   For a text-only search-only pre-index (no embeddings), use
   `pixi run --manifest-path .agents/pixi.toml -e default memory-reindex-search`
   (`basic-memory reindex --search --project main`).
5. Verify status/freshness:
   `./polyorch.sh agents status` (read-only freshness block: canonical vs mirror hash/missing/
   extra/changed + index-behind advisory), `python3 scripts/agents/test_memory_mcp.py`
   (deterministic required lane).

## FastEmbed Cache And Offline Use

- Default local semantic model is `fastembed` / `bge-small-en-v1.5`; per-repo cache lives under
  `.cache/agents-kit/memory/basic-memory/state/fastembed_cache`.
- Operator prewarm: run `memory-index` once with network available to populate the cache.
- Optional shared/offline cache: set an absolute, existing, validated `FASTEMBED_CACHE_PATH`
  (policy allowlisted; symlink/owner/mode rejected) and `HF_HUB_OFFLINE=1`. Do not commit model
  files. Missing cache in offline mode fails loudly; fall back to text mode/search-only or
  direct canonical reads.
- Never set `BASIC_MEMORY_CLOUD_*`/API keys; the launcher forces
  `BASIC_MEMORY_FORCE_LOCAL=true` + `BASIC_MEMORY_EXPLICIT_ROUTING=true`, plus
  `READ_ONLY=true`, `INDEX_CHANGES=false`, `AUTO_UPDATE=false`, `NO_PROMOS=1`,
  `CLOUD_PROMO_OPT_OUT=true`, `FASTMCP_CHECK_FOR_UPDATES=off`, `HF_HUB_DISABLE_TELEMETRY=1`.

## Probe And Verification Lanes

- Required deterministic gate (`scripts/agents/test_memory_mcp.py`) is Python-only:
  policy/descriptor/rules/freshness/path/launcher-static tests; no Node, Pixi, basic-memory,
  network, repo cache, or DB.
- Optional real probe (`scripts/check.sh mcp-probe` / `PYTHONPATH=tools/AgentsKit python3 -m
  agents_kit.mcp.probe --repo . --memory-policy scripts/agents/memory-env-policy.json
  --server "$(PYTHONPATH=tools/AgentsKit python3 -m agents_kit.memory_policy --repo . --policy
  scripts/agents/memory-env-policy.json --server)"`) creates a private temp root and
  invokes the real launcher chain via explicit `--probe-mode --probe-root <dir>`; seeds a note,
  runs search-only pre-index, verifies exact 11-tool allowlist, annotation regression signal,
  hidden `bm_write` rejection, text search, temp-root immutability, and unchanged canonical +
  repo cache. Visible `SKIP` when unprovisioned; never silent pass.
- `docs/governance/memory-mcp-proactive-evidence.md` records baseline/trial evidence linked to
  the untouched upstream ADR-0046 rollout record (no call-count CI gate).

## Failures And Escalation

- `PROBE FAIL: tool allowlist drift` / version mismatch: fail closed; bump pin only after
  `tools/list` snapshot/diff review and descriptor/tests/docs update; do not widen silently.
- Freshness says `stale`/`index-behind`: run step 3 then step 4; check mirror/cache ownership.
- `bm_search` fails or reports `Project not found`: run `./polyorch.sh agents sync`, then
  `pixi run --manifest-path .agents/pixi.toml -e default memory-index`, and verify a real
  `bm_search`; if the disposable cache project DB is still inconsistent, remove
  `.cache/agents-kit/memory/basic-memory` and re-run sync + index (never edit canonical `.agents/memorys`).
- Missing `basic-memory` / Pixi: `./polyorch.sh mcp setup`; unprovisioned probe is a visible SKIP.
- Repo cache changed during isolated probe: stop; treat as containment bug and investigate before
  trusting the launcher. Never edit `.cache` as canonical memory.

## Owner

PolyOrch maintainer owns this runbook, host policy values/tests; AgentsKit upstream owns
generic `memory_descriptor`/`memory_policy`/`memory_task`, offline launcher/launcher
materialization and `agents_kit.mcp.probe` APIs plus generated markers.
