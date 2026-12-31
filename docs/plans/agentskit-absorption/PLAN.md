# AgentsKit Absorption Implementation Plan

> **Status: adjudicated 2026-12-31 (round 1: 6/6 user-adjudicated one by one;
> expert-panel review 2026-12-31 with 3 read-only lenses; round 2: 8/8
> findings-remediation items user-adjudicated one by one; third re-review r3
> closed prior findings and r4 fixes applied to remaining high/medium gaps);
> P1-P5 complete locally (Linux-host verified; final close-out P5-6).** Single plan, multi-phase P1-P5, full absorption of PolyOrch's
> agent-governance mechanisms into the `tools/AgentsKit` submodule so the host
> keeps only data, policy, and a thin forwarding entrypoint. Supersedes D66
> ruling 3 (MCP provisioning kept in PolyOrch) and extends
> [`../agentskit-upstream-feedback/PLAN.md`](../agentskit-upstream-feedback/PLAN.md)
> (overlapping batches are absorbed here; that plan's upstream intake mapping still
> applies). No code, script, schema, config, or gate is changed by this document.

**For agentic workers:** REQUIRED SUB-SKILL: use
`parallel-subagent-delivery` (multi-task dispatch) or `executing-plans` (inline)
to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Move every generic implementation and operation of agent governance
(skill/rule/role/team checks, hub and registry rendering, memory freshness and
wrapper policy mechanics, MCP pin/provision/probe/launch lifecycle) into
AgentsKit; PolyOrch keeps only `.agents/` content/data, repository policy, the
gate leg census, and a thin forwarding layer.

**Architecture:** `polyorch.sh` stays a pure dispatcher. `scripts/agents/` shrinks
to an existence/pin guard plus forwarding to `tools/AgentsKit/scripts/dev.py`
(which runs `python3 -m agents_kit`). Read-only commands fail closed offline when
the submodule is missing; write commands or explicit `--fetch` may initialize the
submodule and must verify the pin afterward. Each absorption item is a closed loop
(seven steps, below).

**Tech Stack:** Python 3.8+ standard-library AgentsKit (`tools/AgentsKit`
submodule, MIT), Bash/Python PolyOrch gates, JSON/TOML/YAML frontmatter, Git
hooks, `scripts/check.sh` legs.

**Spec:** This document (Baseline Inventory, Contracts, Adjudication Record,
Phases, Acceptance Matrix, Rollback).

## Global Constraints

- **Mechanism vs policy:** generic mechanisms live in AgentsKit; PolyOrch keeps
  only `.agents/` content, repository policy data (e.g. budgets, allowlists,
  acceptance-line policy, env policy values, MCP pins, `scripts/check.sh --list`
  census), and the thin entrypoint. No project-specific policy or product facts
  are upstreamed.
- **Read-only purity:** read commands never run network commands, never
  auto-initialize the submodule, and stay offline-capable. Only explicit write
  commands or `--fetch` may run `git submodule update --init --recursive`.
- **Pin integrity:** on the real in-repo submodule path, the marker file
  (`tools/AgentsKit/scripts/dev.py`) must exist and the checked-out commit must
  match `pin` in `docs/governance/agentskit-status.json` (same rule as the
  existing `scripts/ci/check-agentskit-boundary.py`, kept in sync); mismatch
  fails closed. "Real in-repo path" is the default mode; it is exempted only
  when a temp fixture runs with `POLYORCH_AGENTSKIT_DEV` set (test-only, skips
  the pin comparison, NOT used by production pre-commit; `mcp_cli.py:468` also
  reads it until P5-5 deletes the script). The staged transport below uses a
  separate internal variable and does not count as exemption: it still
  pin-checks the real checkout. The guard exposes a repo-root override seam
  (argument/env) that explicitly opts the target repo into strict pin
  enforcement, so the negative proof (wrong pin fails closed) runs in a
  temporary git repo without being exempted by the temp-path check and without
  mutating the real submodule. `AGENTS_KIT_FORBID_DEV=1` is an upstream
  kill-switch for upstream dev-mode variables only (`AGENTS_KIT_DEV`/
  `AGENTS_KIT_BIN`/`--kit-bin`); the host guard implements its own equivalent
  refusal of `POLYORCH_AGENTSKIT_DEV` when set.
- **No in-place submodule edits:** upstream change first, then host pin bump and
  `agentskit-status.json` update; never edit the submodule worktree from host
  changes.
- **No gate weakening:** C0/C2 stay binding; migrated gates keep negative proofs
  (planted violation -> observed red -> restored green); no finding is filtered
  or dropped to get green.
- **English artifacts (C4):** plan, code comments, docs, commit messages stay
  English; upstream CLI strings carry both `en` and `zh-CN` mirrors where
  upstream requires it.
- **License boundary (D66/D71):** AgentsKit is MIT; do not copy its
  `packs/`/`templates/` content into PolyOrch (`pack_copy_allowed` stays false).
- **MCP safety:** provisioning installs only project-locally, never global `-g`,
  requires an explicit command to touch the network, and keeps version pin data
  host-owned as data.
- **Authorization:** no upstream commit/push, host push, tag, or release from
  this plan without explicit per-item user approval; keep upstream and host
  verification claims honest.

## Startup and Guard Contracts

- **Marker and pin:** `tools/AgentsKit/scripts/dev.py`; pin from
  `docs/governance/agentskit-status.json`.
- **Read commands:** fast fail offline with hint `run ./polyorch.sh agents sync
  or git submodule update --init --recursive`, never network or write. In P1
  this guard applies to the agents-side entrypoint; the host MCP commands keep
  current behavior until P5 wires the same guard.
- **Write commands or explicit `--fetch`:** run submodule init if needed, verify
  pin, then forward; any failure aborts without partial continuation. Writes
  auto-init only when the marker is missing. `--fetch` is a host guard flag:
  consumed and stripped by the guard (never passed upstream; upstream `sync`
  has no such flag), accepted only on write commands, and it forces
  fetch/checkout of the pinned submodule commit even when the marker exists
  (e.g. drift repair, offline cache refresh); read commands reject it with
  usage error exit 2.
- **First-time initialization:** `bootstrap.sh` stays untouched (D65 Linux x64
  contributor contract); first init happens automatically on the first write
  command, or manually via git; both steps are documented in `CONTRIBUTING.md`
  and the guard's missing-marker hint.
- **Staged transport (D66 ruling 6):** pre-commit `check --staged` materializes
  the staged index and invokes AgentsKit from the real checkout. The transport
  variable that points the staged run at the real checkout is distinct from the
  test-only `POLYORCH_AGENTSKIT_DEV`; it still verifies the real checkout's pin
  against `agentskit-status.json`. The host staged wrapper stays until all host
  checks are migrated; later decision is delegated to upstream `check --staged`
  only after parity tests pass.
- **Test override:** `POLYORCH_AGENTSKIT_DEV` remains the explicit test/local
  AgentsKit path override; a dedicated negative test proves real-path pin
  mismatch fails closed, and fixture updates in `test_agents.py` document the
  override contract.

## CLI Compatibility Contract

- `polyorch.sh -h` and subcommand `-h`/`--help` exit 0, print current command
  lists, and perform no network/write; `-h` help is offline even when the
  submodule is missing. Explicit exception: `mcp usage -h` with a
  missing/invalid AgentsKit helper keeps exit 1 + the fixed error message
  (`test_mcp_usage_cli.py:166-188` frozen behavior); this exception is removed
  only by a later ruled item.
- No-args behavior is pinned per entrypoint: `./polyorch.sh agents` defaults to
  `status`, `./polyorch.sh mcp` and `mcp_cli.py` default to `status`; direct
  `agents-cli.py` with no args prints help and exits 0 (current behavior kept or
  deliberately changed with tests).
- Unknown subcommand exits non-zero (target 2, matching `mcp_cli.py`/`polyorch.sh`
  convention) with usage on stderr; existing tests updated deliberately.
- `--fetch`: host guard flag accepted only on write commands, stripped before
  forwarding; documented in `-h` usage and guarded by tests.
- `check --staged`: staged-snapshot semantics preserved (see staged transport);
  host wrapper output/exit code frozen by tests until delegated upstream.
- `mcp setup [--force]`, `mcp usage` flags (`--repo/--since/--now/--server/
  --all-projects/--db/--json/--watch/--interval`), missing-helper exit 1 and
  upstream exit-code propagation stay in the contract.
- `stdout`/`stderr` shape and stable prefixes of forwarded commands are frozen
  by golden/parser tests before forwarding changes; help/doc strings asserted in
  `README.md`/`README_zh.md`/`scripts/agents/test_mcp_usage_cli.py` are updated
  in the same item that changes them; pre-existing stale references
  (`.agents/skills/memory-curation/SKILL.md:45,49`,
  `.agents/skills/skill-authoring/SKILL.md:52,62`, `README_zh.md:29`
  nonexistent commands) are cleaned up in the relevant item.
- MCP commands are handled together in P5: the host command set today is
  `status | pins | setup | sync | index | usage` (`mcp_cli.py:2,524-541`),
  writes are `setup/sync/index`, reads are `status/pins/usage`; upstream
  `list/enable/disable` and helper actions `probe/launch` are new commands
  whose introduction/help/contracts must be ruled in the P5 item before being
  exposed, and `enable`/`disable` are mutating writes; `status` must include
  host pin/install state before any forwarding switch.

## Baseline and File Inventory

### `scripts/agents/` file dispositions

| File | Disposition | Phase/item |
|---|---|---|
| `agents-cli.py` | Host thin forwarding layer (shrinks; keeps guard); composite delegate calls stay until each migrated check lands (P2-P4); `memory_freshness()` removed; `_check_staged` wrapper kept until all host checks migrated | P1-1, P1-2, P2-P4, P4-1 |
| `agent_common.py` | Host helper for remaining host scripts and `test_agents.py:274`; delete at final shrink when unused | P5-6 |
| `mcp_cli.py` | Host until P5; delete after parity | P5-2, P5-3 |
| `mcp_probe.py` | Host until P5; delete after parity | P5-2, P5-3 |
| `mcp-launch.sh` | Host until P5; delete after parity; resolve name collision with upstream generated `scripts/agents/mcp-launch.*` | P5-1, P5-3 |
| `mcp-serve.mjs` | Host until P5; delete after parity | P5-1, P5-3 |
| `mcp-servers.json` | Host pin data (stays data) | P5-2 |
| `serena-launch.sh` | Host launcher until P5 launcher item covers serena | P5-1, P5-3 |
| `memory_descriptor.py` | Host until P4-2; delete after parity | P4-2 |
| `memory_task.py` | Host until P4-3; delete after parity | P4-3 |
| `memory-env-policy.json` | Host policy data (stays) | P4-2 |
| `hubs-links.py` | Upstream marker/budget renderer (P3-1) then template/registry/memory-digest generation (P3-2); delete only after P3-2 parity (it also generates `CONSTRAINTS.md`/`SKILL.md`/digest) | P3-1, P3-2 |
| `skills-links.py` | Upstream skill checks; delete after parity | P2-1 |
| `agent-lint.py` | Upstream structural lint (policy data e.g. "My acceptance", DEFERRED stays host config); delete after parity | P2-2 |
| `rule-ref-lint.py` | Upstream rule reference checks; delete after parity | P2-3 |
| `rule-ref-allowlist.txt` | Host data: move PIT ids into `.agents/targets.json` inline allow config (upstream has no allowlist-file flag), then delete the file after parity | P2-3 |
| `gate-mcp.py` | Upstream mount/MCP lock; delete after parity | P2-3 |
| `check-generated-tracked.py` | Upstream generated-file check; delete after parity | P2-4 |
| `check-inventory.py` | Upstream generic inventory check; delete after parity | P3-3 |
| `check-quotas.py` | Upstream generic quotas check; delete after parity | P3-3 |
| `check-manifest.py` | Host product policy (Cargo workspace version/manifest); stays host | — |
| `../decisions_archive.py` (`scripts/decisions_archive.py`) | Imported by `hubs-links.py` and `context-budget-check.py`; keep host until both consumers are absorbed, then re-home its chunk/index mechanism upstream or explicitly keep as host memory-policy helper | P3-2, P3-4 |
| `../context-budget-check.py` (`scripts/context-budget-check.py`) | Host gate wrapper until P3-4 absorbs reusable mechanism; then rewire/delete | P3-4 |
| `../gate-memory-digest.sh` | Host leg script depending on `polyorch-memory` marker region; rewire to upstream marker digest check | P3-1, P3-2 |
| `../gate-context-budget.sh` | Host leg script invoking `context-budget-check.py`; rewire | P3-4 |

### Host tests

| File | Handling |
|---|---|
| `test_agents.py` | Migrate per item; fixture override/pin contract (P1-1/P1-2); message/schema assertions updated with each migrated check (P2/P3/P4/P5); selected by `test_agents.py` from host repo; stays host test under `scripts/agents/` |
| `test_mcp_usage_cli.py` | Help/README/exit-code assertions updated in P1 CLI contract item; remaining MCP forwarding tests at P5 |
| `test_memory_mcp.py` | Loads `memory_task`, `memory_descriptor`, `mcp_probe`, `agents-cli`, `gate-mcp`, `skills-links` at import time and calls `skills-links`/`gate-mcp`/`check-quotas`/`agents_cli.memory_freshness`: trim/migrate in each item that deletes or changes those scripts (P2-1, P2-3, P3-3, P4-1, P4-2, P4-3, P5) so the `gate-agents` leg never breaks |
| `test_memory_mcp_probe.py` | Loads `mcp_probe.py` and runs `memory_descriptor.py --server`; adapt or retire in P4-2 (before `memory_descriptor.py` deletion), runner wired or explicitly retired at P4-3 (currently not in any check leg) |

### `scripts/check.sh` legs touching deleted/moved scripts

| Leg | Current command(s) | Rewire item |
|---|---|---|
| `skill-lint` | `skills-links.py --self-test && check` | P2-1 |
| `gate-agents` | `agents-cli.py check`, `agent-lint.py`, `test_agents.py`, `test_mcp_usage_cli.py`, `test_memory_mcp.py` | P1/P2/P3/P4 |
| `gate-mcp` | `gate-mcp.py` | P2-3 |
| `context-budget` | `gate-context-budget.sh` -> `context-budget-check.py` | P3-4 |
| `generated-tracked` | `check-generated-tracked.py` | P2-4 |
| `rule-ref-lint` | `rule-ref-lint.py --self-test && rule-ref-lint.py` | P2-3 |
| `inventory` | `check-inventory.py --self-test && check-inventory.py` | P3-3 |
| `quotas` | `check-quotas.py --self-test && check-quotas.py` | P3-3 |
| `mcp-probe` | `mcp_probe.py`, `memory_descriptor.py` (line 103 invocation), hardcoded npm/pixi paths | P4-2 rewrites the `check.sh:103` memory_descriptor invocation (no silent `|| true` drop) and adapts imports/calls; P4-3 adapts; P5 delete/replace |
| `memory-digest` | `scripts/gate-memory-digest.sh` (parses `polyorch-memory` region rendered by `hubs-links.py`) | P3-1/P3-2 |
| `agentskit-boundary` | `scripts/ci/check-agentskit-boundary.py` already enforces submodule HEAD == pin | stays, aligned with wrapper guard |
| `manifest` | `check-manifest.py` | stays host |
| `entry` | `check-entry.sh` asserts `agents status`/`mcp status` exit 0 | P1/P5 update |

Every rewired leg keeps its `--self-test`/negative-proof command; `scripts/check.sh
--list` census is compared before/after each item and generated `CONSTRAINTS.md`
regenerated if leg names/count change.

### Callers and generated layers

| Caller | What changes | Phase |
|---|---|---|
| `polyorch.sh` | Help text for `agents`/`mcp` subcommands; branch target if scripts move | P1/P5 |
| `.agents/pixi.toml` | Tasks referencing deleted scripts (`agents`, `gate-agents`, `gate-mcp`, `mcp`, `mcp-memory`, `memory-*`, `mcp-serena`) | P2-P5 |
| `.agents/targets.json` | `memory.command`/`hosts[].mcp_launcher` launcher path | P4/P5 |
| `.agents/mcp.json` | Launcher entries/overrides | P5 |
| `.mcp.json`, `.opencode/opencode.json` | Generated launchers re-rendered via sync | P5 |
| `scripts/gate-context-budget.sh`, `scripts/check-entry.sh` | Invocations tied to host scripts | P3/P1/P5 |
| `scripts/agents/test_*.py`, `scripts/hooks/pre-commit` | Staged/guard/test wiring | P1 onward |
| `.agents/skills/*/SKILL.md`, `TRIGGERS.md` | Backticked script paths (`skills-links.py`, `gate-mcp.py`, `mcp_cli.py`, `hubs-links.py`, `agent_common.py`, `agents-cli.py`, `rule-ref-allowlist.txt`, `mcp-servers.json`), stale references in `memory-curation`/`skill-authoring` | per item |
| `.agents/rules/common/{tool-routing,performance,security,constraints,hooks,lesson-memory,patterns}.md`, `rust/hooks.md`, `on-demand/edit-safety-details.md` | Script path/reference updates (`tool-routing.md`, `performance.md` context-budget path, `security.md` `.npm-prefix` path, etc.) | per item |
| `.agents/agents/agent-infra.md`, generated `.opencode/agents/agent-infra.md`, `.agents/teams/*.md`, `.agents/templates/CONSTRAINTS.md` | Role/team/template references to `scripts/agents/**` and generated header text | P3/P5 |
| `.agents/memorys/conventions.md`, `.agents/AGENTS.md`, `AGENTS.md`, `.agents/memorys/backlog.md`, `status.md` | Command/path references; generated regions via sync; context-budget numbers | per item |
| `.gitignore`, `.agents/rules/common/security.md` | `scripts/agents/.npm-prefix/` path references if renamed | P5 |
| `README.md`, `README_zh.md` | Exact `mcp ...` command strings asserted by tests; stale command list in `README_zh.md` | P1/P5 |
| `docs/governance/memory-mcp-runbook.md`, `CONTRIBUTING.md` | Runbook commands; submodule first-init steps (two options) added to `CONTRIBUTING.md` (no governance command doc exists under `docs/derived`; `environment.md` stays D65-only) | P4/P1 docs |

### Upstream capability baselines (reuse-first, verify before each phase)

| Phase | Upstream already has | Remaining work (config enable + parity + delete, not new build) |
|---|---|---|
| P2 | skill/rule/role/team/memory gates, generated-file checks (`agents_kit/gates/*`; `governance.py` already checks role/team and generated-tracked; `rules.py` has citation allowlist + mount lock) | enable via `targets.json`/config (e.g. `rule_lint`/`skill_lint`/`governance_lint`), verify host policy parity (PIT allowlist ids, acceptance-line policy), migrate tests and delete host scripts |
| P3 | root-doc markers (`agents-skills`/`agents-memory`/`agents-mcp`), templates | per-marker ownership/compact-budget config; marker role schema extension; command-list data source; inventory/quotas/budget checks |
| P4 | memory descriptor API, recursive mirror, index freshness checks, optional structured memory lint (`gates/memory.py`) | host freshness status forwarding; env-policy mechanics; wrapper launcher; verify host policy parity and delete host scripts |
| P5 | `mcp list|status|usage|enable|disable`, launcher templates (Python; PATH-based node resolution, no probe-mode) | pin registry schema, project-local provisioning (npm/pixi/Playwright), probe, launcher parity (pixi-env node discovery, `POLYORCH_AGENT_ROOT`, `--probe-mode --probe-root` protocol) and path-collision resolution, index |

## Adjudication Record

### Round 1 (2026-12-31, user-adjudicated one by one)

| # | Decision | Ruling | Key note |
|---|---|---|---|
| 1 | Responsibility boundary | **A** | Generic mechanisms move into AgentsKit; host keeps data, policy, thin forwarding |
| 2 | Missing-submodule bootstrap | **A** | Read commands fail closed offline; write commands or `--fetch` may auto-init; verify pin |
| 3 | Plan shape | Custom | One plan, multi-phase P, full migration, item-by-item verification |
| 4 | Phase order | **A** | Risk-ascending P1-P5 |
| 5 | MCP lifecycle ownership | **A** | Move lifecycle into AgentsKit as opt-in commands with safety guardrails |
| 6 | Item acceptance and rollback | **A** | Per-item closed loop; revert on failure |

### Round 2 (2026-12-31 panel remediation, user-adjudicated one by one)

| # | Decision | Ruling | Key note |
|---|---|---|---|
| 7 | Baseline inventory and disposition tables before any code | **A** | Add Baseline section (this document); no code before inventory is accepted |
| 8 | Pin guard vs tests/override | **A** | Real path hard pin check; explicit test-only override skips comparison with negative proof |
| 9 | First submodule init ownership | **A** | `bootstrap.sh` untouched; write-command auto-init or manual git; docs state both |
| 10 | P1 forwarding scope and CLI contract | **A** | P1 = guard + agents-side pure forwarding + CLI contract tests; all MCP commands move to P5 |
| 11 | Acceptance form | **A** | Automated Test and Acceptance Matrix + fixed commands + evidence file + negative proofs all phases |
| 12 | Upstream authorization/pin order and rollback | **A** | Seven-step loop incl. approval/push/pin/status; per-item `git revert`; declined fallback all phases |
| 13 | P5 decomposition and reuse-first baseline | **A** | Upstream capability table per phase; P5 split into sub-items (pin registry, provisioning, probe/launcher/index, host switch, delete, final verify) |
| 14 | Reference/doc/help updates and doc gates | **A** | Per-item reference updates, sync/regeneration, doc gates in matrix, `--list` comparison |

## Per-Item Closed Loop (seven steps)

1. User approves this item.
2. Upstream implementation + tests (EN docs + required `zh-CN` mirrors, ADR/PROTOCOL
   where upstream requires) committed and pushed upstream main.
3. Host pin bump: update submodule pointer and `docs/governance/agentskit-status.json`
   (`pin`, `upstream_remote_main`, `local_commits_not_on_remote`,
   `pin_in_remote`, fetch check date, `checked`); boundary gate green.
4. Switch host forwarding/wiring; update callers, help text, references.
5. Migrate host tests; update fixtures/negative proofs.
6. Delete old host implementation; regenerate layers (`agents-cli.py sync`,
   `CONSTRAINTS.md`, `CONTEXT-BUDGET.md`); run `scripts/check.sh --list` comparison.
7. Record evidence in `docs/governance/agentskit-absorption-evidence.md` and close
   with verification commands green.

Declined/unauthorized items in any phase keep the host implementation unchanged and
are listed in Open Items with reason; never silently deleted or marked done.

## Phase P1 - Entry plumbing, agents forwarding, CLI contract

- [x] P1-1: Marker/pin guard + write-only auto-init + `--fetch`; define "real
  in-repo path" predicate (temp fixture / override exempt), repo-root override
  seam for negative tests, staged transport variable (real checkout, still
  pin-checked) distinct from test-only `POLYORCH_AGENTSKIT_DEV`; align with
  `scripts/ci/check-agentskit-boundary.py` and name `AGENTS_KIT_FORBID_DEV=1`;
  read-command offline fail-closed diagnostics naming git command and `agents
  sync`; negative proofs: wrong pin in temp git repo fails closed, read command
  makes no network/write, `POLYORCH_AGENTSKIT_DEV` override documented test-only.
  Update `test_agents.py` fixture override contract; add first-init steps to
  `CONTRIBUTING.md` and the guard hint.
- [x] P1-2: Slim `agents-cli.py` incrementally: remove duplicate AgentsKit JSON
  re-emit with output-shape golden/parser tests; unknown subcommand exits
  non-zero (2) with updated test; `-h`/no-args/exit-code behavior pinned by
  tests. **Keep** composite delegate calls (`skills-links`, `hubs-links`,
  `agent-lint`, memory freshness) and the `_check_staged` host wrapper until
  each corresponding P2-P4 item lands; only then remove that delegate.
- [x] P1-3: CLI contract and documentation sweep: `polyorch.sh` usage text, script
  help/docstrings, `--fetch` documented/accepted only on write commands and
  stripped by guard, `README.md`/`README_zh.md` strings, `scripts/check-entry.sh`
  assertions, `test_mcp_usage_cli.py` help assertions; clean stale references
  (`memory-curation` SKILL, `skill-authoring` SKILL, `README_zh.md` command list).
  MCP read/write commands stay as-is until P5.
- [x] P1-4: Verify (recorded in
  [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)):
  host wrapper/contract tests, `agents-cli.py check`, doc gates and available
  local legs green; re-run on Linux x64 with bash 5.0.17 closed the macOS
  environment blockers: `check.sh --strict` rc=0 (ok=38 skip=0 fail=0),
  `cargo test --workspace --locked` rc=0 (862 passed, 0 failed/ignored),
  `test_mcp_usage_cli.py` 6 OK, `test_memory_mcp.py` 11 OK. P1-4 complete
  end-to-end.

## Phase P2 - Read-only checks to upstream

- [x] P2-1: Upstream skill checks (enable/verify existing upstream skill gate
  parity vs host policy); migrate tests, trim `test_memory_mcp.py`'s
  `skills-links` usage, delete `skills-links.py`, rewire `skill-lint` leg.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P2-1 (strict `skill_lint` config with allowlists; upstream 4 tests OK; host
  29+11 tests OK; planted-violation red/green proofs; script deleted, census
  unchanged at 38 legs).
- [x] P2-2: Upstream role/team structural lint (verify `governance.py` parity,
  host policy values in config); migrate tests, delete `agent-lint.py`.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P2-2 (strict `governance_lint` with `require_acceptance`; upstream 4 tests OK;
  host 30+11 tests OK; planted role/team red/green proofs; host tools/model and
  team bullet assertions preserved; script deleted, census unchanged at 38).
- [x] P2-3: Upstream rule reference integrity + mount/MCP lock (enable/verify
  existing upstream `rules.py` parity); move `rule-ref-allowlist.txt` IDs into
  `.agents/targets.json` and delete the file; trim `test_memory_mcp.py`'s
  `gate-mcp` usage; migrate tests, delete `rule-ref-lint.py` and `gate-mcp.py`,
  rewire legs.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P2-3 (strict `rule_lint` with migrated allow_ids/allow_paths/router rule;
  upstream 3 tests OK; host 31+11 tests OK; planted ref/path/router red/green
  proofs; host `tools[...]`/descriptor router policy test retained; both scripts
  and allowlist file deleted, census unchanged at 38).
- [x] P2-4: Upstream generated-file tracked/not-ignored check (verify existing
  `governance.py` parity); migrate tests, delete `check-generated-tracked.py`,
  rewire leg.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P2-4 (strict `governance_lint.generated_tracked` with 11 explicit generated
  paths; upstream 4 tests OK; host 32+11 tests OK; untracked/missing/ignored/
  unavailable red/green proofs; staged snapshot `.git` pointer; script deleted,
  census unchanged at 38).
- [x] P2-5: Verify each item and phase end per matrix; negative proofs recorded.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P2-5 (upstream focused suites 11 tests OK; `cargo test --workspace --locked`
  862 passed/0 failed; `check.sh --strict` 38 legs green; staged/pre-commit/
  doc gates green; residual-scan clean).

## Phase P3 - Rendering and generation to upstream

- [x] P3-1: Upstream per-marker ownership/compact-budget markers for AGENTS.md
  regions (host config data); verify parity for `polyorch-skills`/
  `polyorch-memory` regions and `gate-memory-digest.sh` input; do not delete
  `hubs-links.py` yet.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P3-1 (`root_docs` explicit markers/managed/compact summary/16 KiB budget;
  upstream `test_root_docs` 6 tests OK; host 33+11 tests OK; project markers
  unmanaged + gate-memory-digest input + budget red/green proofs; hubs-links
  retained).
- [x] P3-2: Upstream template-driven `CONSTRAINTS.md`, `SKILL.md` and memory
  digest generation from `.agents/templates/` + command-list data source;
  rewire `gate-memory-digest.sh`/tasks, migrate tests, then delete `hubs-links.py`;
  resolve `decisions_archive.py` disposition (re-home mechanism upstream or
  keep as host memory-policy helper).
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P3-2 (upstream local commit `9b4d540`: `repo_templates` + decision archive
  re-home; upstream selected 15 tests OK; host 33+11 tests OK; byte-identical
  rendered outputs; planted drift/source/missing/invalid red/green proofs;
  `hubs-links.py` deleted; `gate-memory-digest.sh` rewired; local carry pin
  recorded pending upstream push).
- [x] P3-3: Upstream inventory/quotas checks absorbing `check-inventory.py` and
  `check-quotas.py`; trim `test_memory_mcp.py`'s quotas usage; migrate tests,
  delete scripts, rewire legs.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P3-3 (upstream local commit `007b725`: `inventory_lint` + `quota_lint`;
  upstream selected 17 tests OK; host 34+10 tests OK; planted inventory/quota
  red/green proofs; both scripts deleted, legs rewired, census unchanged at 38;
  local carry pin recorded pending upstream push).
- [x] P3-4: Upstream generic budget gate absorbing reusable mechanism of
  `context-budget-check.py` (host budget numbers stay data); rewire
  `gate-context-budget.sh`, resolve `decisions_archive.py` consumer, delete host
  implementation after parity.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P3-4 (upstream local commit `3e864ad`: `budget_lint` + inventory sync/check;
  upstream selected 24 tests OK; host 35+10 tests OK; planted budget/inventory
  red/green proofs; host script deleted, leg rewired, decisions_archive shim
  disposition recorded, census unchanged at 38; local carry pin recorded).
- [x] P3-5: Verify each item and phase end per matrix; sync byte-identical,
  check read-only, negative proofs recorded.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P3-5 (`cargo test --workspace --locked` 862 passed/0 failed; `check.sh --strict`
  38 legs green; sync dry-run/no-change; check read-only; staged/pre-commit/doc
  gates green; upstream selected 24 tests + self-check/docs green; residual scan
  clean).

## Phase P4 - Memory mechanics to upstream

- [x] P4-1: Upstream read-only memory freshness comparison absorbing
  `memory_freshness()`; name and rewire its host callers — `agents-cli.py`
  `_memory_status_block`/`_sync`/`_status` (status freshness line output frozen
  or replaced with upstream status) and `test_memory_mcp.py:278-320` — migrate
  tests, remove host comparison.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P4-1 (upstream local commit `6aa1ceb`: `memory_freshness` + tests/docs;
  upstream selected 23 tests OK; host removes `memory_freshness`, rewires
  status block; host 35+6+11 tests OK; planted mtime/mirror red/green proofs;
  local carry pin recorded; census 38).
- [x] P4-2: Upstream generic env-policy/descriptor mechanics absorbing
  `memory_descriptor.py` and policy schema of `memory-env-policy.json` (values
  stay host data); adapt `mcp_probe.py` imports/calls that load
  `memory_descriptor`/`memory_task`; rewrite `scripts/check.sh:103`'s
  `memory_descriptor.py --server` invocation to the upstream equivalent (no
  silent `|| true` probe drop); adapt/retire `test_memory_mcp_probe.py` and
  `test_memory_mcp.py` descriptor usage; migrate tests, delete script after
  parity.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P4-2 (upstream local commit `fdfbdc0`: `memory_policy` schema/resolver/CLI +
  tests/docs; upstream selected 26 tests OK; host script deleted and all callers
  rewired; `check.sh` probe drop removed; host 35+6+11 tests OK and optional
  probe 2 OK; planted version-pin red/green proof; census 38).
- [x] P4-3: Upstream generic memory task wrapper absorbing `memory_task.py`;
  pixi tasks stay host entries pointing to upstream command; adapt
  `mcp_probe.py` usages; migrate/retire `test_memory_mcp.py`/`test_memory_mcp_probe.py`;
  delete wrapper.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P4-3 (upstream local commit `ab61c73`: `memory_task` wrapper + policy fields
  + tests/docs; upstream selected 30 tests OK; host wrapper deleted, Pixi tasks
  and probe rewired; host 35+6+11 tests OK and optional probe 2 OK; planted
  forced-env red/green proof; census 38).
- [x] P4-4: Upstream optional generic memory lint verification (upstream
  `gates/memory.py` already exists; enable/verify parity vs host policy, host
  policy stays host data); declined items listed in Open Items explicitly.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P4-4 (no upstream change; host `memory_lint` policy locked in tests; upstream
  selected 30 tests OK; host planted dangling red/green proof; no host lint
  implementation; no declined items).
- [x] P4-5: Verify each item and phase end per matrix including negative proofs.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P4-5 (`cargo test --workspace --locked` 862 passed/0 failed; `check.sh --strict`
  38 legs green; sync dry-run/no-change; check read-only; staged/pre-commit/doc
  gates green; upstream selected 49 tests + self-check/docs green; host 36+6+11
  tests + optional probe 2 green; residual scan clean).

## Phase P5 - MCP lifecycle to upstream

- [x] P5-1: Upstream pin registry schema (`mcp-servers.json` shape) and MCP
  lifecycle CLI command parity: upstream already has `list/status/usage/
  enable/disable`; add or map upstream equivalents for every host command
  before host switch — `pins`, `sync` alias, `setup --force`, `index` — and
  decide host exposure of upstream-only commands/helper actions
  (`list/enable/disable` writes, `probe/launch`); help/error contract; docs
  (EN/zh-CN), tests.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P5-1 (upstream local commit `dbb7aa4`: pin schema + `pins/setup/sync/index`
  commands, EN/zh docs and tests; host exposure ruled: list/status/usage/pins/
  setup/sync/index/enable/disable CLI, enable/disable config-only writes,
  probe/launch not CLI actions; upstream selected 68 tests OK; planted `-g`
  red/green proof; local carry pin recorded; census 38).
- [x] P5-2: Upstream project-local provisioning: npm/pixi/Playwright installs
  only project-locally (no `-g`), explicit command required for network, clean
  child env, SKIP exit 3 parity, install-state path; tests + docs.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P5-2 (upstream local commit `cb3b223`: token validation, `--` guard, clean
  env/install-state/mixed-SKIP/read-only-no-provision tests, docs; upstream
  selected 70 tests OK; planted env-leak red/green proof; local carry pin
  recorded; census 38).
- [x] P5-3: Upstream probe + offline launcher: pixi-env node discovery,
  `POLYORCH_AGENT_ROOT`, `--probe-mode --probe-root` protocol, serena/memory
  entries, index command; launcher default must be offline
  (`allow_fetch` default false / `AGENTS_KIT_MCP_OFFLINE`, no implicit
  `npx`/`pixi run` install on launch; negative proof that launch performs no
  network/fetch), resolution of `scripts/agents/mcp-launch.*` name collision
  with upstream generated files; define the materialization mechanism for an
  already-initialized repo (upstream `init` refuses it and `sync` does not
  render launchers; upstream must expose launcher rendering via sync/upgrade
  or a dedicated command, without running `agents-kit init` per D66 ruling 3);
  discharge D66 ruling 3 preconditions explicitly; tests + docs.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P5-3 (upstream local commit `08b8e28`: offline default launcher, pixi-env
  discovery/agent-root/probe protocol, `mcp.probe` module helper, `sync
  --launchers` collision-safe materialization, docs/self-host refresh; upstream
  selected 88 tests OK; planted collision-guard red/green proof; D66r3
  preconditions discharged with P5-5 host retirement sequence; local carry pin
  recorded; census 38).
- [x] P5-4: Host switches all MCP commands to forwarded calls with ruled CLI
  contract (status parity oracle including host pin/install state; read/write
  split derived from real host set `status/pins/setup/sync/index/usage` plus
  any ruled new commands); version pins and `.agents/mcp.json` launcher data
  stay host; migrate `test_mcp_usage_cli.py`/MCP tests; update `-h`/README/
  runbook; fix `check-entry.sh` assertions.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P5-4 (upstream local commit `70a5699`: `mcp status` pin/toolchain/canonical
  state; host `mcp_cli.py` thin forwarder + guard/read-write split/--fetch;
  usage frozen contract retained; README/polyorch/runbook/check-entry/tests
  migrated; upstream selected 89 tests OK; host 36+8+11+2 tests OK; local carry
  pin recorded; census 38).
- [x] P5-5: Delete `mcp_cli.py`, `mcp_probe.py`, `mcp-launch.sh`,
  `mcp-serve.mjs`, `serena-launch.sh` (when covered) and update
  `.agents/targets.json`, `.agents/mcp.json`, `.agents/pixi.toml`, `.gitignore`
  (if `.npm-prefix` path changes), `polyorch.sh`, `scripts/check.sh` `mcp-probe`
  leg, generated `.mcp.json`/`.opencode/opencode.json` via sync, runbook and
  references.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P5-5 (upstream fix `b8826d1`; host scripts deleted and folded into
  `agents-cli.py mcp`; configs/memory/serena/probe/check leg/runbook/tests
  migrated; upstream launchers materialized via sync --launchers; boundary
  generated-output allowlist with self-test; upstream selected 89 tests OK;
  host 36+8+11+2 tests, check-entry and strict 38 legs green).
- [x] P5-6: Final shrink/close-out + verify (guards extended to MCP entrypoint
  in P5-4): `scripts/agents/` keeps only thin
  forwarding/guard, host data (`mcp-servers.json`, `memory-env-policy.json`,
  `check-manifest.py`) and retained host tests (`test_agents.py`,
  `test_mcp_usage_cli.py`, `test_memory_mcp*.py` unless relocated with a
  recorded location); delete `agent_common.py` when unused; safety negative
  proofs (no global install, network gating, SKIP exit 3, clean env); update
  `agentskit-status.json`, plan indexes, status/memory notes; final
  `cargo test --workspace --locked` + `check.sh --strict` green.
  Evidence: [`../../governance/agentskit-absorption-evidence.md`](../../governance/agentskit-absorption-evidence.md)
  P5-6 (`agent_common.py` retired + thin-layer test; final inventory/negative
  proofs; D106/status/plan index/status JSON updated; cargo + strict + sync
  idempotent + check read-only + upstream/host suites green).

## Automated Test and Acceptance Matrix

Evidence file: `docs/governance/agentskit-absorption-evidence.md` (per item:
commands, actual output summary, negative proof observation, census diff).

| Scope | Commands | Negative proof |
|---|---|---|
| Every item | item-specific upstream/host tests; `python3 scripts/agents/agents-cli.py check`; `python3 scripts/agents/agents-cli.py check --staged`; pre-commit hook invocation; `bash scripts/check.sh --strict`; `bash scripts/check.sh --list` census compare; doc gates (`scripts/check-docs-links.py`, `scripts/check-promises.py`, `scripts/check-doc-recon.py`, `scripts/check-agents-links.py`) and the `scripts-lint` leg | mutated copy/planted violation for the changed check observed red then restored green |
| Guard/pin item | wrapper tests, `python3 scripts/ci/check-agentskit-boundary.py --self-test && python3 scripts/ci/check-agentskit-boundary.py`; missing-marker read test (assert no network/write); staged `check --staged` pin check | wrong pin in temporary git repo fails closed; `POLYORCH_AGENTSKIT_DEV` override negative test; read command no network/write |
| Each migrated check | upstream unit tests + host `--self-test` parity command replacing old script; leg invocation | planted violation in fixture red -> green |
| P5 MCP safety | forwarded lifecycle tests; registry/prefix/env assertions; launcher offline test | no global `-g` install; network only on explicit command; launcher default performs no implicit fetch/install; missing toolchain SKIP exit 3; clean child env |
| Each phase end | `cargo test --workspace --locked`; `bash scripts/check.sh --strict`; `agents-cli.py sync` idempotence (byte-identical) | n/a (full gate) |

Verification command reference:
`python3 -m unittest discover -s tests` (upstream, from `tools/AgentsKit`),
`python3 tools/AgentsKit/scripts/dev.py --repo . check --json` (host form;
upstream form `PYTHONPATH=tools/AgentsKit python3 -m agents_kit --repo . check --json`
from the host root or `python3 -m unittest discover -s tests` from
`tools/AgentsKit`), `python3 scripts/agents/agents-cli.py check --staged`,
`bash scripts/check.sh --strict`, `bash scripts/check.sh --list`,
`cargo test --workspace --locked`.

## Reference and Documentation Update (per item)

When a script/command is moved or deleted, the same item updates every reference:
`.agents/skills/**` and `TRIGGERS.md`, `.agents/rules/**` (incl. `security.md`
`.npm-prefix` path), `.agents/agents/*.md` and generated `.opencode/agents/*.md`,
`.agents/teams/*.md`, `.agents/templates/CONSTRAINTS.md`, `.agents/memorys/conventions.md`,
`AGENTS.md`/`.agents/AGENTS.md`, `.agents/memorys/backlog.md`/`status.md`,
`README.md`/`README_zh.md`, `polyorch.sh` help, `docs/governance/memory-mcp-runbook.md`,
`CONTRIBUTING.md`, `.gitignore` (if paths change), `.agents/pixi.toml` tasks
(where they exist) and `.agents/mcp.json`/`.agents/targets.json`; then run
`agents-cli.py sync`, regenerate `CONSTRAINTS.md` and
`docs/governance/CONTEXT-BUDGET.md` if inputs changed. `docs/derived/environment.md`
stays D65 bootstrap-only and has no governance command references.

## Rollback

Before each item record the baseline commit/tag. Each item lands as its own
commit(s); on any red step revert that item only (`git revert` including pin
pointer and restored host scripts/tests) and stop; never leave a half-switched
state or stack fixes. Upstream push and host pin bump are separable commits so
the host can revert a pin independently of upstream history.

## Acceptance Criteria

- Every item completed the seven-step loop with recorded commands/results in the
  evidence file and matrix rows satisfied.
- Final `scripts/agents/` contains only thin forwarding/guard files, retained
  host tests and host data/policy files listed in the inventory; no duplicated
  mechanism implementation.
- Read-only commands are offline-clean; write commands may initialize and verify
  pin; `POLYORCH_AGENTSKIT_DEV` documented test-only with negative proof.
- CLI contract preserved/updated deliberately: `-h` exit 0 offline, default
  subcommands, unknown subcommand exit 2, frozen output shapes/goldens, MCP
  read/write classification correct.
- `scripts/check.sh --strict` green with unchanged or explicitly recorded census
  (38 legs), generated `CONSTRAINTS.md`/`CONTEXT-BUDGET.md` fresh, no weakened or
  removed gate, negative proofs preserved for all migrated checks (including P4/P5).
- No AgentsKit pack/template content copied into PolyOrch; license/attribution
  records updated per pin bump.

## Open Items / Deferred Decisions

- Upstream owner approval and ADR/plan number allocation for each batch;
  upstream long-range 0.2/0.3.x sequencing constraints from
  [`../agentskit-upstream-feedback/PLAN.md`](../agentskit-upstream-feedback/PLAN.md)
  still apply.
- **Upstream push pending explicit authorization:** 11 local AgentsKit commits
  (`9b4d540`, `007b725`, `3e864ad`, `6aa1ceb`, `fdfbdc0`, `ab61c73`, `dbb7aa4`,
  `cb3b223`, `08b8e28`, `70a5699`, `b8826d1`; pin `b8826d1`, local carry policy
  approved) are not pushed; `pin_in_remote=false`.
- Upstream may decline generic memory lint, inventory/quota/budget checks, or MCP
  lifecycle positioning; any declined item stays host-implemented and is listed
  here explicitly with reason. Current status: none declined — upstream accepted
  structured memory lint and inventory/quota/budget checks (P3-3/P3-4/P4-4);
  optional `evidence_lint` remains off by host policy choice, not a declined
  mechanism.
- Upstream suite baseline failures recorded in D102 are environmental; each pin
  bump reports the comparison honestly.
- `pack_copy_allowed` stays false; any future pack/template copy needs a new
  ruling and NOTICE/license review.
