# AgentsKit Absorption Evidence

> Per-item verification record for
> [`../plans/agentskit-absorption/PLAN.md`](../plans/agentskit-absorption/PLAN.md).
> Commands are run from the repository root on the local development host
> (macOS, bash 3.2) unless noted; environment-blocked entries are recorded
> honestly and are not claimed green.

## P1 - Entry plumbing, agents forwarding, CLI contract

### P1-1 guard/pin contract (`c2714d9`)

- `python3 -m unittest scripts.agents.test_agents -k GuardContractTest -v`:
  5 tests OK (pin match/mismatch fail-closed, missing marker read fail-closed
  without write, dev override + `AGENTS_KIT_FORBID_DEV` refusal, staged transport
  strict pin check, write auto-init/`--fetch` git submodule update commands).
- Negative proofs in `GuardContractTest`: temp git repo with wrong pin returns 1
  (`pin mismatch`); read commands return 1 with hint and do not create marker;
  `check --fetch` returns 2; missing marker read leaves `dev.py` absent.
- Real repository `python3 scripts/agents/agents-cli.py check` rc=0
  (`HEAD b980d85 == pin b980d85`); `check --fetch` rc=2.

### P1-2 agents-cli slim + CLI contract (`364142d`)

- `python3 scripts/agents/test_agents.py`: 28 tests OK.
- New tests: `test_cli_help_noargs_unknown_contract` (`-h`/no-args 0, unknown 2
  stderr), `test_agentskit_check_output_is_forwarded_shape` (no duplicate
  `== agents-kit:` re-emit; upstream `[severity] CODE path:` shape),
  `test_help_and_noargs_are_offline_even_without_submodule`.
- `python3 scripts/agents/agents-cli.py check --staged` rc=0.

### P1-3 docs/help/references (`b460df9`)

- `python3 -m unittest scripts.agents.test_mcp_usage_cli.McpUsageForwarderTest.test_help_surfaces_and_readme_mirrors`:
  OK (help surfaces, `sync [--fetch]`, submodule hint, README mirrors, no stale
  `README_zh` commands).
- `bash scripts/check-entry.sh`: ok entry contract (incl. `agents -h` 0 and
  unknown agents subcommand 2).
- `python3 scripts/check-agents-links.py`: ok.

### P1-4 phase acceptance

Passing on this host:

- `python3 scripts/agents/agents-cli.py check` rc=0 (8 pre-existing warnings);
  `check --staged` rc=0.
- `python3 scripts/agents/test_agents.py`: 28 tests OK.
- `python3 scripts/check-docs-links.py`: ok; `check-promises.py`: ok;
  `check-doc-recon.py`: ok; `check-conventions.py`: ok;
  `check-agents-links.py`: ok; `scripts/scripts_lint.py`: ok.
- `bash scripts/check-entry.sh`: ok; `check-numbering.sh`: PASS;
  `gate-memory-digest.sh`: ok; `gate-context-budget.sh`: ok.
- `python3 scripts/ci/check-agentskit-boundary.py --self-test && ...`: ok.
- `bash scripts/check.sh --list`: 38 legs.

Environment-blocked on the original macOS host (not caused by the plan changes;
files under test were not modified by P1), **all closed by the Linux-host re-run
below**:

- `bash scripts/check.sh --strict`: rc=1, `ok=0 skip=0 optional_skip=0 fail=38`.
  Every leg fails at `scripts/lib/gate-protocol.sh:89: local: -A: invalid option`
  because macOS system bash is 3.2 (`local -A` requires bash 4+); a Linux host
  with bash >=4 is required to run the full strict gate.
- `cargo test --workspace --locked`: rc=101, compile errors in
  `polyorch-core` tests on macOS type differences (e.g.
  `crates/polyorch-core/src/fs.rs:2565`: `mode_t` is `u16` on this host while
  `file_kind` expects `u32`); product target is Linux x64.
- `python3 scripts/agents/test_mcp_usage_cli.py`: 6 tests, 1 failure
  `test_full_chain_pty_watch_ctrl_c_130_no_traceback_cursor_restore`
  (terminal restore escape `\x1b[?25h` absent after SIGINT; rc=130 reached;
  `mcp_cli.py`/upstream watch code untouched by P1).
- `python3 scripts/agents/test_memory_mcp.py`: 11 tests, 1 error
  `test_probe_root_validation_and_ambient_env_isolation`
  (`probe root must stay under the system temp directory`; macOS
  `TemporaryDirectory` under `/var/folders/...` vs expected `/tmp`); script
  untouched by P1.

P1-4 status (macOS host, original record): plan/documentation and available
local checks green; full strict gate and Rust workspace tests were
environment-blocked on the macOS host and deferred to a supported Linux host.

### P1-4 Linux-host re-run (2026-12-31, Linux x86_64, GNU bash 5.0.17)

Re-run of the environment-blocked gates on Linux x64 with bash >= 4 (no code or
script changes; working tree clean at the recorded commits after P1):

- `bash scripts/check.sh --strict`: rc=0,
  `mode=strict ok=38 skip=0 optional_skip=0 fail=0`.
- `cargo test --workspace --locked`: rc=0, 67 test binaries, 862 passed,
  0 failed, 0 ignored.
- `python3 scripts/agents/test_mcp_usage_cli.py`: rc=0, Ran 6 tests, OK
  (PTY watch SIGINT cursor-restore test passes on Linux).
- `python3 scripts/agents/test_memory_mcp.py`: rc=0, Ran 11 tests, OK
  (probe-root temp-dir validation passes on Linux).

Environment-blocked items: closed. P1-4 is complete end-to-end on the
supported Linux x64 host.

## P2 - Read-only checks to upstream

### P2-1 upstream skill checks (strict `skill_lint`)

Upstream capability verified against pinned submodule `tools/AgentsKit`
(`HEAD b980d8588e571aa8be00f838bc12d4dc28ae592a`, matching
`docs/governance/agentskit-status.json` pin and `origin/main`). Upstream
already provides `SkillLintSpec` + `agents_kit/gates/skills.py` strict profile
(ADR-0053); no upstream edits were needed.

Enabled in `.agents/targets.json`:

```json
"skill_lint": {
  "profile": "strict",
  "triggers_file": "TRIGGERS.md",
  "triggers_severity": "error",
  "allow_commands": ["ponytail-audit", "ponytail-review", "review-hardcode"],
  "allow_paths": [
    "./x.md",
    "scripts/agents/",
    "scripts/agents/agent_common.py",
    "scripts/agents/hubs-links.py",
    "scripts/agents/mcp-servers.json",
    "scripts/check-agents-links.py",
    "scripts/check-entry.sh",
    "scripts/check.sh",
    "scripts/ctest.sh",
    "scripts/gate.sh"
  ]
}
```

Parity check against the removed host `skills-links.py`:

- Covered by upstream strict gate: skill name/dir match, description required
  and <=1024 chars, strict YAML frontmatter escapes (`SKILL_FRONTMATTER_INVALID`),
  `@file` refs (`SKILL_REFERENCE_MISSING`), backticked `/skill` refs with the
  three-command allowlist (`SKILL_COMMAND_REF_MISSING`), skill-local relative
  links/paths (`SKILL_LINK_BROKEN`/`SKILL_PATH_MISSING`), TRIGGERS.md single
  owner per skill/unknown/duplicate owner/unrouted at error severity and missing
  TRIGGERS file. `allow_paths` preserves the prior behavior for repo-root path
  tokens in skill prose (upstream strict otherwise treats any `scripts/...`
  token as skill-local).
- Retained as host policy assertions in `scripts/agents/test_memory_mcp.py`
  (run by the `gate-agents` leg): table-wide duplicate trigger-phrase scan,
  memory-curation description frozen trigger-phrase alignment and no
  propose/staging wording, and the host <=800-line skill file cap (upstream
  only warns at >500 body lines). These are project policy data/assertions, not
  duplicated mechanism scripts.
- Deleted `scripts/agents/skills-links.py`; removed its delegate calls from
  `scripts/agents/agents-cli.py` and its missing-delegate test entry; rewired
  `scripts/check.sh` `skill-lint` leg to `python3 scripts/agents/agents-cli.py check`;
  removed its load from `test_memory_mcp.py`; updated stale references in
  `.agents/skills/TRIGGERS.md`, `repo-audit/SKILL.md`, `skill-authoring/SKILL.md`.

Verification (Linux x86_64, bash 5.0.17):

- `cd tools/AgentsKit && python3 -m unittest tests.test_skill_lint -v`: 4 tests OK.
- `python3 tools/AgentsKit/scripts/dev.py --repo . check --json`: rc=0,
  `ok=true errors=0 warnings=8` (6 pre-existing `ROLE_FIELD_DROPPED`, 1
  `MCP_PIXI_TASK_MISSING`, 1 `SKILL_BODY_TOO_LONG` warning for book-to-skill).
- `python3 scripts/agents/agents-cli.py check`: rc=0 (8 warnings).
- `python3 scripts/agents/test_agents.py`: 29 tests OK.
- `python3 scripts/agents/test_memory_mcp.py`: 11 tests OK.
- Negative proof (direct upstream gate): planted in `.agents/skills/skill-router/SKILL.md`
  an invalid `\q` escape, dangling `@missing-asset.md` and `/ghost-skill`, and
  renamed the TRIGGERS owner to `ghost-skill`; `dev.py check --json` returned
  rc=1 with `SKILL_FRONTMATTER_INVALID`, `SKILL_REFERENCE_MISSING`,
  `SKILL_COMMAND_REF_MISSING`, `SKILL_TRIGGER_OWNER_UNKNOWN`,
  `SKILL_TRIGGER_UNROUTED`; restored -> rc=0 (only pre-existing warnings).
- Negative proof (migrated host policy): planted duplicate `think first` phrase
  in `TRIGGERS.md` -> `test_memory_mcp.py` rc=1 (`duplicate TRIGGERS.md phrase`);
  planted changed memory-curation trigger phrase -> rc=1; restored -> rc=0.
- `bash scripts/check.sh --strict`: rc=0, `mode=strict ok=38 skip=0
  optional_skip=0 fail=0`; `bash scripts/check.sh --list`: 38 legs (census
  unchanged).
- `python3 scripts/agents/agents-cli.py check --staged`: rc=0;
  `sh scripts/hooks/pre-commit`: rc=0.
- Doc/static gates: `check-docs-links.py` ok, `check-promises.py` ok,
  `check-doc-recon.py` ok, `check-agents-links.py` ok, `scripts_lint.py` ok,
  `context-budget-check.py` ok (`instructions=54931/65536 bytes`).

### P2-2 upstream role/team structural lint (`governance_lint`)

Upstream capability verified in pinned `tools/AgentsKit` (`HEAD b980d858...`,
matching `docs/governance/agentskit-status.json`): `GovernanceGate` +
`governance_lint` strict profile already implements role/team structure lint
(ADR-0055); no upstream edits needed.

Enabled in `.agents/targets.json`:

```json
"governance_lint": {
  "profile": "strict",
  "require_acceptance": true
}
```

(`generated_tracked` left false; `check-generated-tracked.py` migration is
P2-4.)

Parity check against the removed host `agent-lint.py`:

- Covered by upstream strict gate: role name/description/mode non-empty
  (`ROLE_FIELD_MISSING`), role name matches filename (`ROLE_NAME_MISMATCH`),
  non-empty `My acceptance:` line (`ROLE_ACCEPTANCE_MISSING`), team
  name/description/lead/members required (`TEAM_FIELD_MISSING`), and
  lead/members reference existing roles (`TEAM_ROLE_MISSING`). Missing role/team
  frontmatter is also reported by upstream `SkillsGate`
  (`AGENT_FRONTMATTER_MISSING`/`TEAM_FRONTMATTER_MISSING`).
- Preserved as host policy assertions in `scripts/agents/test_agents.py`
  (run by `gate-agents`): role frontmatter requires `tools` and `model` keys
  (upstream strict only requires name/description/mode), team body bullet
  ``- `role` `` members must exist, and canonical `governance_lint` config values
  stay asserted. `DEFERRED` remains a host convention (no current role uses it).
- Deleted `scripts/agents/agent-lint.py`; removed its delegate from
  `scripts/agents/agents-cli.py` and `scripts/check.sh` `gate-agents` leg;
  removed its missing-delegate test entry; updated stale references in
  `.agents/skills/repo-audit/SKILL.md`. `check-quotas.py` remains until P3-3.

Verification (Linux x86_64, bash 5.0.17):

- `cd tools/AgentsKit && python3 -m unittest tests.test_governance_lint -v`:
  4 tests OK.
- `python3 tools/AgentsKit/scripts/dev.py --repo . check --json`: rc=0,
  `ok=true errors=0 warnings=8` (pre-existing warnings only).
- `python3 scripts/agents/agents-cli.py check`: rc=0 (8 warnings).
- `python3 scripts/agents/test_agents.py`: 30 tests OK.
- `python3 scripts/agents/test_memory_mcp.py`: 11 tests OK.
- Negative proof (direct upstream gate): planted wrong role name + removed
  `My acceptance:` in `code-reviewer.md` and added `ghost-role` to
  `delivery-review.md` members; `dev.py check --json` returned rc=1 with
  `ROLE_NAME_MISMATCH`, `ROLE_ACCEPTANCE_MISSING`, `TEAM_ROLE_MISSING`;
  restored -> rc=0 (only pre-existing warnings).
- Negative proof (migrated host policy): removed `tools:` from a role ->
  `test_agents.py` rc=1 (`missing tools`); replaced a team body bullet with
  `ghost-role` -> rc=1 (`member bullet ghost-role`); restored -> rc=0.
- Permanent host negative test: `test_role_team_governance_lint_is_red`
  asserts planted acceptance/team-role violations red then restored green.
- Phase-end checks: `bash scripts/check.sh --strict` -> `ok=38 skip=0
  optional_skip=0 fail=0`; `agents-cli.py check --staged` and
  `sh scripts/hooks/pre-commit` rc=0; doc gates + `scripts-lint` +
  `context-budget-check.py` green; census 38 legs unchanged.

### P2-3 upstream rule reference + MCP router/mount lock (`rule_lint`)

Upstream capability verified in pinned `tools/AgentsKit` (`HEAD b980d858...`,
matching `docs/governance/agentskit-status.json`): `RulesGate` +
`rule_lint` strict profile (ADR-0054) covers C/D/PIT citation resolution,
backticked repository path checks, MCP router lock (`mcp_router_rule`), enabled
server routing, unknown/inactive server references, and opencode
`instructions[]` mount checks; no upstream edits needed.

Enabled in `.agents/targets.json`:

```json
"rule_lint": {
  "profile": "strict",
  "allow_ids": [
    "PIT-81", "PIT-84", "PIT-85", "PIT-88", "PIT-98", "PIT-120",
    "D3", "D49", "PIT-199", "D0001", "D0051"
  ],
  "allow_paths": ["<37 existing historical/runtime path tokens>"],
  "mcp_router_rule": "rules/common/tool-routing.md"
}
```

The six PIT external IDs came from `scripts/agents/rule-ref-allowlist.txt`
(deleted). Upstream `rule_lint` scans the whole `.agents/**/*.md` tree (host
`rule-ref-lint.py` scanned only `.agents/rules/**`) and its heading regexes use
colon/zero-padding rules; the extra IDs (`D3`, `D49`, `PIT-199`, `D0001`,
`D0051`) and 37 existing path tokens (archive/old-line references and ignored
runtime dirs `.agents/.pixi`/`.agents/.lsp-prefix`) preserve the historical
non-failing references while keeping new missing refs/paths red. Upstream
intentionally ignores fenced code blocks for ref/path checks.

Parity check against the removed host scripts:

- `rule-ref-lint.py` covered by upstream `rule_lint`:
  `RULE_REFERENCE_MISSING` + `RULE_PATH_MISSING`; allow IDs now live in
  `.agents/targets.json` (`rule_lint.allow_ids`).
- `gate-mcp.py` covered by upstream `rule_lint`: enabled `.agents/mcp.json`
  servers and derived memory server must be named in `tool-routing.md`
  (`RULE_MCP_SERVER_UNROUTED`), unknown `local-*` names rejected
  (`RULE_MCP_SERVER_UNKNOWN`), router file missing
  (`RULE_MCP_ROUTER_MISSING`), router not mounted/instructions missing
  (`RULE_MCP_ROUTER_NOT_MOUNTED`/`RULE_INSTRUCTION_MISSING`).
- Host-only policy retained in `scripts/agents/test_memory_mcp.py` (run by
  `gate-agents`): real-repo router lock asserts every enabled + active derived
  memory server is named, `tools["..."]` tokens (upstream only matches
  `local-*`) are known/active, `tool-routing.md` is mounted, and the live memory
  descriptor is not fail-closed. Descriptor custom/disabled/unsupported tests
  remain; upgraded `test_agents.py` fixture links read-only repo surfaces so
  upstream whole-`.agents` path checks work in the isolated fixture.
- Deleted `scripts/agents/rule-ref-lint.py`, `scripts/agents/gate-mcp.py`,
  `scripts/agents/rule-ref-allowlist.txt`; rewired `check.sh`
  `rule-ref-lint`/`gate-mcp` legs to `agents-cli.py check`; removed the stale
  `.agents/pixi.toml` `gate-mcp` task; updated `tool-routing.md`,
  `edit-safety-details.md`, `repo-audit/SKILL.md`; migrated `test_memory_mcp.py`
  (removed `gate-mcp` load/mock test, added host router policy test and quota
  test) and added `test_rule_reference_and_mcp_router_lock_are_red` in
  `test_agents.py`.

Verification (Linux x86_64, bash 5.0.17):

- `cd tools/AgentsKit && python3 -m unittest tests.test_rule_lint -v`: 3 tests OK.
- `python3 tools/AgentsKit/scripts/dev.py --repo . check --json`: rc=0,
  `ok=true errors=0 warnings=8` (pre-existing warnings only).
- `python3 scripts/agents/agents-cli.py check`: rc=0 (8 warnings).
- `python3 scripts/agents/test_agents.py`: 31 tests OK.
- `python3 scripts/agents/test_memory_mcp.py`: 11 tests OK.
- Negative proofs (direct upstream gate): planted `PIT-999` +
  `` `scripts/missing-p23.sh` `` in `.agents/rules/common/security.md` ->
  rc=1 `RULE_REFERENCE_MISSING` + `RULE_PATH_MISSING`; planted
  `local-ghost-server` replacing `local-playwright` in `tool-routing.md` ->
  rc=1 `RULE_MCP_SERVER_UNKNOWN` + `RULE_MCP_SERVER_UNROUTED`; restored -> rc=0.
- Negative proof (migrated host policy): planted
  `tools["unknown-server"].x` in `tool-routing.md` -> `test_memory_mcp.py` rc=1;
  restored -> rc=0. Permanent host negative test in `test_agents.py` for
  missing rule ref/path + router lock.
- Phase-end checks: `bash scripts/check.sh --strict` -> `ok=38 skip=0
  optional_skip=0 fail=0`; `agents-cli.py check --staged` and
  `sh scripts/hooks/pre-commit` rc=0; doc gates + `scripts-lint` +
  `context-budget-check.py` green; census 38 legs unchanged.

### P2-4 upstream generated-file tracked/not-ignored check (`governance_lint`)

Upstream capability verified in pinned `tools/AgentsKit` (`HEAD b980d858...`,
matching `docs/governance/agentskit-status.json`): `GovernanceGate` already
implements `generated_tracked` (ADR-0055) with missing/untracked/ignored/
unavailable findings and staged `git_repo` plumbing; no upstream edits needed.

Enabled in `.agents/targets.json`:

```json
"governance_lint": {
  "profile": "strict",
  "require_acceptance": true,
  "generated_tracked": true,
  "generated_paths": [
    "AGENTS.md", "CONSTRAINTS.md", "SKILL.md", ".mcp.json",
    ".opencode/opencode.json",
    ".opencode/agents/agent-infra.md", ".opencode/agents/build-ci.md",
    ".opencode/agents/cmake-surface.md", ".opencode/agents/code-reviewer.md",
    ".opencode/agents/evidence-critic.md", ".opencode/agents/release-captain.md"
  ]
}
```

Parity check against the removed host `check-generated-tracked.py`:

- Covered by upstream `governance_lint.generated_tracked`: missing
  (`GENERATED_TRACKED_MISSING`), untracked (`GENERATED_TRACKED_UNTRACKED`),
  ignored (`GENERATED_TRACKED_IGNORED`), plus missing/non-git worktree
  (`GENERATED_TRACKED_UNAVAILABLE`). Paths are explicit host policy data; the
  six role-card paths match `.agents/agents/*.md` sources (role count/source
  presence stays asserted in `test_agents.py`).
- Host `check --staged` transport (P1 staged snapshot) now creates a temporary
  `.git` symlink in the snapshot directory so upstream `generated_tracked` sees
  the staged git index; the real worktree remains untouched.
- Deleted `scripts/agents/check-generated-tracked.py`; rewired `check.sh`
  `generated-tracked` leg to `agents-cli.py check`; migrated `test_agents.py`
  fixture to initialize a git index with the generated paths staged and
  replaced the script test with upstream-code red/green coverage for untracked,
  missing, ignored, and unavailable (no-git) cases.

Verification (Linux x86_64, bash 5.0.17):

- `cd tools/AgentsKit && python3 -m unittest tests.test_governance_lint -v`:
  4 tests OK.
- `python3 tools/AgentsKit/scripts/dev.py --repo . check --json`: rc=0,
  `ok=true errors=0 warnings=8` (pre-existing warnings only).
- `python3 scripts/agents/agents-cli.py check`: rc=0 (8 warnings).
- `python3 scripts/agents/test_agents.py`: 32 tests OK.
- `python3 scripts/agents/test_memory_mcp.py`: 11 tests OK.
- Negative proof (permanent `test_agents.py` cases): `git rm --cached`
  role card -> red `GENERATED_TRACKED_UNTRACKED`; delete role card -> red
  `GENERATED_TRACKED_MISSING`; ignore untracked role card -> red
  `GENERATED_TRACKED_IGNORED`; remove `.git` -> red
  `GENERATED_TRACKED_UNAVAILABLE`; restore after each -> green.
- Phase-end checks: `bash scripts/check.sh --strict` -> `ok=38 skip=0
  optional_skip=0 fail=0`; `agents-cli.py check --staged` and
  `sh scripts/hooks/pre-commit` rc=0; doc gates + `scripts-lint` +
  `context-budget-check.py` green; census 38 legs unchanged.

### P2-5 phase-end verification

Phase P2 complete locally on Linux x86_64 (bash 5.0.17); all four items migrated
to upstream config with host policy assertions retained and negative proofs
recorded above (P2-1 skill, P2-2 role/team, P2-3 rules/MCP router, P2-4
generated-tracked).

- Upstream focused suites: `python3 -m unittest tests.test_skill_lint
  tests.test_governance_lint tests.test_rule_lint -v` from `tools/AgentsKit`:
  11 tests OK.
- `cargo test --workspace --locked`: rc=0, 67 test binaries, 862 passed,
  0 failed, 0 ignored.
- `bash scripts/check.sh --strict`: rc=0, `mode=strict ok=38 skip=0
  optional_skip=0 fail=0`; `bash scripts/check.sh --list`: 38 legs (census
  unchanged since P1).
- `python3 scripts/agents/agents-cli.py check`: rc=0 (8 pre-existing warnings);
  `agents-cli.py check --staged` + `sh scripts/hooks/pre-commit`: rc=0.
- Doc/static gates: `check-docs-links.py`, `check-promises.py`,
  `check-doc-recon.py`, `check-agents-links.py`, `scripts_lint.py`,
  `context-budget-check.py` all green (`instructions=54967/65536 bytes`).
- Residual-scan: no active references to deleted P2 host scripts
  (`skills-links.py`, `agent-lint.py`, `rule-ref-lint.py`, `gate-mcp.py`,
  `rule-ref-allowlist.txt`, `check-generated-tracked.py`) in `scripts/agents`,
  `scripts/check.sh`, `.agents/skills`, `.agents/rules`, `.agents/pixi.toml`,
  `.agents/targets.json`, root docs, or `docs/derived`; historical plans/records
  keep prior names intentionally.
- P2-5 status: complete; ready for P3-1 after explicit authorization.

## P3 - Rendering and generation to upstream

### P3-1 upstream root-doc per-marker ownership and compact/budget markers

Upstream capability verified in pinned `tools/AgentsKit` (`HEAD b980d858...`,
matching `docs/governance/agentskit-status.json`): `RootDocsSpec` already
implements ADR-0050 marker role mapping, managed subset, compact skills summary,
and per-root-document `max_bytes`; no upstream edits needed.

Updated `.agents/targets.json` `root_docs` host config data:

```json
"root_docs": {
  "markers": {
    "skills": "polyorch-skills",
    "memory": "agents-memory",
    "mcp": "agents-mcp"
  },
  "managed": ["memory", "mcp"],
  "skills_summary": "compact",
  "max_bytes": 16384
}
```

Parity verified for host-owned regions and gate input:

- `polyorch-skills` and `polyorch-memory` stay project-owned/unmanaged by
  upstream (upstream drift ignores their stale content; host `hubs-links.py`
  and `gate-memory-digest.sh` still detect drift). Mapping `skills` to
  `polyorch-skills` while keeping it out of `managed` documents ownership in
  config data; `managed` remains `memory`/`mcp` so upstream still renders and
  drift-checks `agents-memory`/`agents-mcp`.
- `skills_summary: compact` is set for the future upstream skills-region
  takeover; `max_bytes: 16384` mirrors the host C8 AGENTS.md cap and produces
  upstream `ROOT_DOC_BUDGET_EXCEEDED` when exceeded.
- `gate-memory-digest.sh` input (`polyorch-memory` region latest D number vs
  active+chunk ledger) verified unchanged; script not rewired/deleted yet
  (upstream decision-digest generation is P3-2).
- `hubs-links.py` retained as required; upstream
  `python3 tools/AgentsKit/scripts/dev.py --repo . sync --dry-run --diff` shows
  no changes for the config change, and host `agents-cli.py sync` reports
  `GATE-HUBS: no change`.

Verification (Linux x86_64, bash 5.0.17):

- `cd tools/AgentsKit && python3 -m unittest tests.test_root_docs -v`: 6 tests OK.
- `python3 tools/AgentsKit/scripts/dev.py --repo . check --json`: rc=0,
  `ok=true errors=0 warnings=8` (pre-existing warnings only).
- `python3 scripts/agents/agents-cli.py check`: rc=0 (8 warnings).
- `python3 scripts/agents/test_agents.py`: 33 tests OK.
- `python3 scripts/agents/test_memory_mcp.py`: 11 tests OK.
- `bash scripts/gate-memory-digest.sh`: ok (`digest D105 = ledger D105`).
- Negative proofs (`test_root_docs_ownership_budget_and_memory_digest_parity`):
  stale `polyorch-memory` -> host check + `gate-memory-digest.sh` red while
  upstream emits no `DRIFT_MARKER_CONTENT`; stale `polyorch-skills` -> host red
  while upstream emits no `DRIFT_MARKER_CONTENT`; stale managed `agents-mcp` ->
  upstream `DRIFT_MARKER_CONTENT` red; padded AGENTS.md over 16 KiB -> upstream
  `ROOT_DOC_BUDGET_EXCEEDED` red; restore after each -> green.
- Phase-end checks: `bash scripts/check.sh --strict` -> `ok=38 skip=0
  optional_skip=0 fail=0`; `agents-cli.py check --staged` and
  `sh scripts/hooks/pre-commit` rc=0; doc gates + `scripts-lint` +
  `context-budget-check.py` green; census 38 legs unchanged.

### P3-2 upstream template-driven repository documents

Upstream AgentsKit change landed locally in `tools/AgentsKit` commit
`9b4d54016702c660072c70bb17dabb882aeb6a81` (`feat(templates): add template-driven
repository documents`; local submodule commit, **not pushed**; host pin/status
records local carry policy; upstream push needs explicit authorization).

Upstream implementation:

- Added optional `targets.json.repo_templates` config validation
  (`agents_kit/config.py`/`model.py`): destination -> template file and/or
  marker renderers (`lines`, `skills`, `decisions`) with fail-closed path/field
  validation.
- Added `agents_kit/repo_templates.py` rendering:
  - `lines` from a configured line source (join + word wrap);
  - `skills` rows from `.agents/skills/*/SKILL.md` (summary policies/limit);
  - `decisions` from active ledger + chunk archive digest values;
  - template placeholders and paired marker replacement preserving narrative
    for marker-only destinations.
- Wired rendering into `desired.py` sync (guarded/transactional planned files),
  `gates/drift.py` read-only `check` (`TEMPLATE_DOC_DRIFT`,
  `TEMPLATE_DOC_MISSING`, `TEMPLATE_DOC_INVALID`), and status config output.
- Re-homed the decision archive mechanism as
  `agents_kit/decision_archive.py` (parse/chunk/index/digest helpers); host
  `scripts/decisions_archive.py` is now a thin forwarding shim.
- Added upstream `tests/test_repo_templates.py` (2 tests: config validation,
  render/sync/check + planted stale/source/missing/invalid red-green proofs) and
  updated EN/zh-CN config/CLI docs.

Host migration:

- `.agents/targets.json` `repo_templates` now drives: `CONSTRAINTS.md`
  (`.agents/templates/CONSTRAINTS.md` + `.agents/check-legs.txt` lines, join
  `", "` wrap 88), `SKILL.md` (`.agents/templates/SKILL.md` + skill registry
  rows template), and `AGENTS.md` markers `polyorch-skills` + `polyorch-memory`
  (new `.agents/templates/agents-skills.md`, `memory-digest.md`; memory digest
  values from active ledger + chunk archive). Rendered outputs are byte-identical
  to the previous host output.
- Leg census moved to data source `.agents/check-legs.txt`; `scripts/check.sh`
  loads it (38 legs output unchanged; missing file fails exit 2).
- Deleted `scripts/agents/hubs-links.py`; removed delegate from
  `scripts/agents/agents-cli.py` sync/check/status and updated skill references
  (`constraint-driven-development`, `repo-audit`). `gate-memory-digest.sh`
  rewired to call `agents-cli.py check` (upstream template drift validates the
  `polyorch-memory` region against the decisions ledger/template).
- `scripts/agents/test_agents.py` updated for `TEMPLATE_DOC_DRIFT` output, the
  `gate-memory-digest.sh` env, and repo-template ownership assertions;
  `decisions_archive.py` forwarding shim keeps its CLI/library contract.

Verification (Linux x86_64, bash 5.0.17):

- Upstream selected suites: `tests.test_repo_templates tests.test_root_docs
  tests.test_memory_lint tests.test_json_contracts` -> 15 tests OK.
  (Known environmental baseline `tests.test_cli` worktrees tests still fail on
  this host's old git lacking `worktree list -z`; unrelated to P3-2.)
- `python3 tools/AgentsKit/scripts/dev.py --repo . check --json`: rc=0,
  `ok=true errors=0 warnings=8`; `sync --dry-run --diff`: no planned changes.
- `python3 scripts/agents/agents-cli.py sync`: rc=0 (no generated drift).
- `python3 scripts/agents/agents-cli.py check`: rc=0 (8 warnings).
- `python3 scripts/agents/test_agents.py`: 33 tests OK;
  `python3 scripts/agents/test_memory_mcp.py`: 11 tests OK.
- `bash scripts/gate-memory-digest.sh`: ok (upstream repo_templates digest
  marker check); `bash scripts/check.sh --list`: 38 legs.
- Negative proofs: upstream test plants stale generated doc, changed source,
  missing destination, missing template -> red (`TEMPLATE_DOC_DRIFT`,
  `TEMPLATE_DOC_MISSING`, `TEMPLATE_DOC_INVALID`) then sync/restore green; host
  `test_agents.py` planted drift for AGENTS.md/SKILL.md/CONSTRAINTS.md yields
  `TEMPLATE_DOC_DRIFT` red then sync repairs green.
- `scripts/ci/check-agentskit-boundary.py`: ok (local carry pin recorded);
  `docs/governance/CONTEXT-BUDGET.md`/doc gates refreshed as needed.

### P3-3 upstream inventory and quota checks

Upstream AgentsKit change landed locally in `tools/AgentsKit` commit
`007b7258668d0be1ecba505cb3797a3d8f2404a4` (`feat(governance): add inventory
and quota lint checks`; local submodule commit, **not pushed**; host pin/status
records local carry policy for `9b4d540` + `007b725`; upstream push needs
explicit authorization).

Upstream implementation:

- Added optional `inventory_lint` validation (`config.py`/`model.py`) and
  `agents_kit/inventory.py`: structure-doc fenced-tree coverage of tracked
  top-level paths (`INVENTORY_STRUCTURE_MISSING`/`INVENTORY_STRUCTURE_OMITS`),
  directory README completeness/absence checks
  (`INVENTORY_README_MISSING`/`INVENTORY_OMITS_FILE`/`INVENTORY_OMITS_DIR`/
  `INVENTORY_ABSENT_FILE`), and `INVENTORY_UNAVAILABLE` for non-git trees.
- Added optional `quota_lint` validation and Markdown-table cap parsing for
  roles/MCP/team members (`QUOTA_CONFIG_MISSING`/`QUOTA_CONFIG_INVALID`/
  `QUOTA_ROLES_EXCEEDED`/`QUOTA_MCP_EXCEEDED`/`QUOTA_TEAM_MEMBERS_EXCEEDED`).
- Wired both into `GovernanceGate` (independently of `governance_lint`),
  exposed parsed config in `status --json`, added upstream
  `tests/test_inventory_quota.py` (3 tests with planted red-green proofs), and
  updated EN/zh-CN configuration/CLI docs. Default behavior remains off.

Host migration:

- `.agents/targets.json` adds host policy data:
  - `inventory_lint`: `AGENTS.md` `STRUCTURE` section; `.agents/rules/README.md`
    inventory over `.agents/rules` with `common`/`on-demand` flat sections and
    `xxx.md` placeholder;
  - `quota_lint`: `.agents/rules/common/agents.md` `Role Roster and Quotas` caps;
    roles `.agents/agents`, MCP `.agents/mcp.json`, teams `.agents/teams`
    ignoring `routing.md`.
- Deleted `scripts/agents/check-inventory.py` and
  `scripts/agents/check-quotas.py`; rewired `check.sh` `inventory`/`quotas`
  legs to `agents-cli.py check` (leg names/38 census unchanged).
- Trimmed `test_memory_mcp.py`'s `check-quotas.py` test; added host
  `test_agents.py` canonical config assertions and
  `test_inventory_and_quota_lint_are_red` (rules README drift ->
  `INVENTORY_OMITS_FILE`, role cap lowered -> `QUOTA_ROLES_EXCEEDED`, restore
  -> green). Fixture git index now stages the full fixture tree for
  inventory_lint.
- Updated `.agents/memorys/conventions.md` C10 repairable command and added
  historical `scripts/agents/check-inventory.py`/`check-quotas.py` tokens to
  `rule_lint.allow_paths` (append-only memory citations); refreshed
  `docs/governance/CONTEXT-BUDGET.md`.

Verification (Linux x86_64, bash 5.0.17):

- Upstream selected suites: `tests.test_inventory_quota tests.test_governance_lint
  tests.test_root_docs tests.test_repo_templates tests.test_json_contracts`
  -> 17 tests OK; upstream self-check `dev.py --repo . check --json` rc=0.
- `python3 tools/AgentsKit/scripts/dev.py --repo . check --json`: rc=0,
  `ok=true errors=0 warnings=8`.
- `python3 scripts/agents/agents-cli.py check`: rc=0 (8 warnings).
- `python3 scripts/agents/test_agents.py`: 34 tests OK;
  `python3 scripts/agents/test_memory_mcp.py`: 10 tests OK.
- Negative proofs: upstream inventory tests cover missing structure/rules
  files/dirs, absent listed file, missing git (`INVENTORY_*`); quota tests cover
  roles/MCP/team over-cap and missing table (`QUOTA_*`) red then repaired green;
  host `test_inventory_and_quota_lint_are_red` covers real fixture red -> restore
  green.
- `scripts/ci/check-agentskit-boundary.py`: ok (local carry pins recorded);
  `bash scripts/check.sh --strict` -> `ok=38 skip=0 fail=0`; staged/pre-commit
  and doc gates green; census 38 legs.

### P3-4 upstream context budget gate and generated inventory

Upstream AgentsKit change landed locally in `tools/AgentsKit` commit
`3e864ad70cb350eb0240d8fc028ce9af15755e2d` (`feat(governance): add context
budget lint and inventory`; local submodule commit, **not pushed**; host
pin/status records local carry policy for `9b4d540` + `007b725` + `3e864ad`;
upstream push needs explicit authorization).

Upstream implementation:

- Added optional `budget_lint` config validation (`config.py`/`model.py`) and
  `agents_kit/budget.py`: instructions JSON list existence/total byte cap,
  per-file caps, docs default/prefix/exact caps, canonical decisions active/chunk
  caps + chunk entry cap/range/contiguity + INDEX freshness + active-tail order,
  and generated inventory render/check from a configured template.
- Wired `budget_findings` into `GovernanceGate`; status config exposes
  `budget_lint`; `desired.py` plans the generated inventory through the guarded
  transaction (sync writes it using planned-file size overrides so repair is
  consistent in one pass). Updated decision archive INDEX header generation.
- Added upstream `tests/test_budget.py` (2 tests: config validation; sync/check
  inventory + planted red/green proofs for status/doc/instructions/inventory/
  decisions) and EN/zh-CN configuration/CLI docs. Default behavior off.

Host migration:

- `.agents/targets.json` `budget_lint` carries all host budget numbers/paths as
  data (instructions 65536; status 8000; AGENTS 16384; active/chunk 256000/64;
  architecture 65536; docs 131072; plans 262144; inventory
  `docs/governance/CONTEXT-BUDGET.md`).
- Added `.agents/templates/CONTEXT-BUDGET.md` with size/cap and row placeholders;
  upstream `sync` regenerated `docs/governance/CONTEXT-BUDGET.md` (header now
  points to AgentsKit `budget_lint`), byte-identical data.
- Deleted `scripts/context-budget-check.py`; rewired `gate-context-budget.sh` to
  `agents-cli.py check` (leg name/38 census unchanged). Updated
  `.agents/memorys/conventions.md` C8 repair commands, `performance.md`,
  `backlog.md`, and regenerated `decisions/INDEX.md` via the `scripts/decisions_archive.py`
  shim.
- `scripts/decisions_archive.py` disposition resolved: mechanism lives upstream
  (`agents_kit/decision_archive.py`, P3-2); the host path remains a thin
  forwarding shim/CLI for `--write-index`/`--check` used by skills/docs only;
  the context-budget consumer is gone.
- `scripts/agents/test_agents.py` fixture removes the deleted script copy, uses
  a writable temp docs overlay for inventory sync, asserts `budget_lint` config,
  and adds `test_budget_inventory_and_docs_are_red` (stale inventory -> sync
  repair; oversized doc; oversized status -> restore green).

Verification (Linux x86_64, bash 5.0.17):

- Upstream selected suites: `tests.test_budget tests.test_inventory_quota
  tests.test_root_docs tests.test_repo_templates tests.test_memory_lint
  tests.test_governance_lint tests.test_json_contracts` -> 24 tests OK;
  upstream self-check `dev.py --repo . check --json` rc=0.
- `python3 tools/AgentsKit/scripts/dev.py --repo . check --json`: rc=0,
  `ok=true errors=0 warnings=8`; `sync` no further drift after inventory regen.
- `python3 scripts/agents/agents-cli.py check`: rc=0 (8 warnings).
- `python3 scripts/agents/test_agents.py`: 35 tests OK;
  `python3 scripts/agents/test_memory_mcp.py`: 10 tests OK.
- Negative proofs: upstream budget tests cover instructions missing/over cap,
  file caps, doc exact/prefix/default caps, active decisions/chunk entries/range,
  missing index, active-tail order, inventory stale/missing + sync repair;
  host `test_budget_inventory_and_docs_are_red` covers stale inventory -> sync
  repair, oversized doc (`BUDGET_DOC_EXCEEDED`), oversized status
  (`BUDGET_FILE_EXCEEDED`) red -> restore green.
- `scripts/ci/check-agentskit-boundary.py`: ok (local carry pins recorded);
  `bash scripts/check.sh --strict` -> `ok=38 skip=0 fail=0`; staged/pre-commit
  and doc gates green; census 38 legs.

### P3-5 phase-end verification

Phase P3 complete locally on Linux x86_64 (bash 5.0.17); all items migrated to
upstream config/mechanisms with host policy data and negative proofs recorded
above (P3-1 root-doc ownership/budget, P3-2 repo templates/decision archive,
P3-3 inventory/quota lint, P3-4 budget lint/inventory).

- `cargo test --workspace --locked`: rc=0, 67 test binaries, 862 passed,
  0 failed, 0 ignored.
- `bash scripts/check.sh --strict`: rc=0, `mode=strict ok=38 skip=0
  optional_skip=0 fail=0`; `bash scripts/check.sh --list`: 38 legs (census
  unchanged since P1).
- Sync idempotence: `python3 tools/AgentsKit/scripts/dev.py --repo . sync
  --dry-run --diff` rc=0 with no planned changes; `agents-cli.py sync` leaves
  `git status --porcelain` byte-identical (no generated drift).
- Check read-only: `agents-cli.py check` leaves `git status --porcelain`
  identical; `agents-cli.py check --staged` and `sh scripts/hooks/pre-commit`
  rc=0.
- Upstream selected suites (`tests.test_budget tests.test_inventory_quota
  tests.test_root_docs tests.test_repo_templates tests.test_memory_lint
  tests.test_governance_lint tests.test_json_contracts`): 24 tests OK; upstream
  self-check `dev.py --repo . check --json`: `ok=true errors=0 warnings=0`;
  upstream `check-doc-links.py`: OK (links/parity/style).
- Doc/static gates: `check-docs-links.py`, `check-promises.py`,
  `check-doc-recon.py`, `check-agents-links.py`, `scripts_lint.py` all green;
  `check-agentskit-boundary.py`: ok (local carry pins `9b4d540`, `007b725`,
  `3e864ad` recorded; upstream push pending explicit authorization).
- Residual scan: no active references to deleted P3 scripts
  (`hubs-links.py`, `check-inventory.py`, `check-quotas.py`,
  `context-budget-check.py`) in `scripts/agents`, `scripts/check.sh`,
  `.agents/skills`, `.agents/rules`, `.agents/templates`, `.agents/pixi.toml`,
  root docs, or `docs/derived`; only `rule_lint.allow_paths` intentionally
  retains historical `check-inventory.py`/`check-quotas.py` tokens for
  append-only memory citations. `scripts/decisions_archive.py` forwarding shim
  disposition recorded in P3-4.
- P3-5 status: complete; ready for P4-1 after explicit authorization.

### P4-1 upstream read-only memory freshness comparison

Upstream AgentsKit change landed locally in `tools/AgentsKit` commit
`6aa1ceb7e5bbb6cf3c864ec629b31b55c7a53caa` (`feat(memory): add read-only mirror
freshness comparison`; local submodule commit, **not pushed**; host pin/status
records local carry policy for `9b4d540` + `007b725` + `3e864ad` + `6aa1ceb`;
upstream push needs explicit authorization).

Upstream implementation:

- Added `agents_kit.memory.memory_freshness(canonical_dir, mirror_dir,
  index_file, decisions_warn_bytes=None)`: read-only canonical/mirror hash and
  mtime comparison returning `fresh`/`stale`/`missing`/`index-behind`, sorted
  canonical/missing/extra/changed relative paths, canonical/mirror counts and
  bytes, decisions bytes, index presence, and optional decisions-size warning.
  Ignores symlinked markdown, never writes, and never touches engine/database/
  network.
- Added upstream `MemoryFreshnessTest` in `tests/test_memory_descriptor.py`
  covering missing/stale/index-behind/fresh/changed/extra states, warning
  threshold, symlink/missing-dir handling; updated EN + zh-CN
  `docs/10-memory-architecture.md`.

Host migration:

- Removed host `memory_freshness()` from `scripts/agents/agents-cli.py`; added
  `_upstream_memory()` to import upstream `agents_kit.memory` from the pinned
  checkout and rewired `_memory_status_block()` to call upstream with host
  policy threshold `decisions_warn_bytes=100000` (keeping status freshness line
  and advisory text, appending host `per C8` reference).
- Migrated `scripts/agents/test_memory_mcp.py` freshness test to upstream
  `memory_freshness`, asserts host `agents_cli.memory_freshness` is gone, and
  adds `test_status_block_uses_upstream_freshness_and_keeps_output` (temp repo
  fresh status line + planted missing mirror note -> stale/missing red then
  restored).

Verification (Linux x86_64, bash 5.0.17):

- Upstream selected memory suites (`tests.test_memory_descriptor
  tests.test_memory_integration tests.test_memory_lint tests.test_memory_security`):
  23 tests OK; upstream self-check `dev.py --repo . check --json` rc=0
  (`ok=true errors=0 warnings=0`); upstream `check-doc-links.py`: OK
  (links/parity/style).
- Negative proof: planted inverted mirror/index mtime comparison in upstream
  `memory_freshness` -> `MemoryFreshnessTest` failed (`1 != 0`); restored ->
  2 tests OK. Host status block planted missing mirror file -> `stale` with
  `missing in mirror: status.md`; restored -> `fresh`.
- Host `agents-cli.py check` rc=0; `test_agents.py` 35 tests OK;
  `test_mcp_usage_cli.py` 6 tests OK; `test_memory_mcp.py` 11 tests OK;
  `check-agentskit-boundary.py`: ok (local carry pin `6aa1ceb` recorded);
  `agents-cli.py status` prints upstream freshness line with `index-behind`
  advisory unchanged.
- Census: `bash scripts/check.sh --list` remains 38 legs; `check.sh --strict`
  rc=0 `ok=38 skip=0 fail=0`; staged/pre-commit/doc gates green.

### P4-2 upstream env-policy schema and descriptor resolver

Upstream AgentsKit change landed locally in `tools/AgentsKit` commit
`fdfbdc0c8afd4b490a1bc088cfaf0c80f8472fe0` (`feat(memory): add env policy
schema and descriptor resolver`; local submodule commit, **not pushed**; host
pin/status records local carry policy for `9b4d540` + `007b725` + `3e864ad` +
`6aa1ceb` + `fdfbdc0`; upstream push needs explicit authorization).

Upstream implementation:

- Added `agents_kit/memory_policy.py`: closed memory env policy schema
  validation (`schema=1`, `backend=basic-memory`, version/registry_alias/server,
  forced_env/allow_env/path_defaults, optional fastembed/probe; unknown/duplicate/
  invalid fields fail closed), `memory_spec_from_repo`, `resolve_memory_descriptor`
  (version pin, supported backend, exact read-only tool allowlist, registry alias,
  non-MCP/unsupported diagnostics, fail-closed result shape), and read-only module
  CLI `python3 -m agents_kit.memory_policy --repo PATH --policy FILE [--json|--server]`.
- Added upstream `tests/test_memory_policy.py` (schema rejection matrix; default/
  custom/markdown/none/reme/sqlite-fts5 resolution; version/alias/tool-allowlist
  drift with patched upstream allowlist; CLI server/json/fail-closed/usage errors)
  and updated EN + zh-CN `docs/10-memory-architecture.md`.

Host migration:

- Deleted `scripts/agents/memory_descriptor.py`; `scripts/agents/agents-cli.py`
  resolves descriptors via upstream `resolve_memory_descriptor` with host policy
  path `scripts/agents/memory-env-policy.json` for status/sync hints;
  `scripts/agents/mcp_probe.py` imports upstream `memory_policy` and resolves via
  the same host policy path.
- `scripts/check.sh` `mcp-probe` leg now calls
  `PYTHONPATH="$PWD/tools/AgentsKit" python3 -m agents_kit.memory_policy --repo
  "$PWD" --policy scripts/agents/memory-env-policy.json --server` and fails the leg
  on non-zero exit (removed silent `2>/dev/null || true` probe drop).
- `scripts/agents/test_memory_mcp.py` uses upstream `memory_policy`
  (`resolve_descriptor` helper + `load_memory_env_policy`), asserts the host script
  is deleted, and keeps host policy value assertions plus mutated schema/missing
  key rejection checks; `scripts/agents/test_memory_mcp_probe.py` invokes the
  upstream module CLI with `PYTHONPATH=tools/AgentsKit`.
- Updated operator runbook (`docs/governance/memory-mcp-runbook.md`) policy owner
  and probe command; host values remain in `scripts/agents/memory-env-policy.json`.

Verification (Linux x86_64, bash 5.0.17):

- Upstream selected suites (`test_memory_policy`, `test_memory_descriptor`,
  `test_memory_integration`, `test_memory_lint`, `test_memory_security`):
  26 tests OK; upstream self-check `dev.py --repo . check --json` rc=0
  (`ok=true errors=0 warnings=0`); upstream `check-doc-links.py`: OK
  (links/parity/style).
- Negative proof: planted disabled version-pin check in upstream
  `memory_policy.resolve_memory_descriptor` -> `MemoryPolicyTest` failed
  (`1 != 0`); restored -> 3 tests OK. Host tests also exercise mutated schema=2
  and missing `forced_env` policy copies raising `MemoryPolicyError`.
- Host tests: `test_agents.py` 35 OK; `test_mcp_usage_cli.py` 6 OK;
  `test_memory_mcp.py` 11 OK; optional `test_memory_mcp_probe.py` 2 OK;
  `agents-cli.py status` freshness output unchanged; upstream CLI prints
  `local-memory-basic-memory` (exit 0); `check-agentskit-boundary.py` ok (local
  carry pin `fdfbdc0` recorded).
- Census: `bash scripts/check.sh --list` remains 38 legs; `check.sh --strict`
  rc=0 `ok=38 skip=0 optional_skip=0 fail=0`; staged/pre-commit/doc gates green.

### P4-3 upstream policy-enforcing memory task wrapper

Upstream AgentsKit change landed locally in `tools/AgentsKit` commit
`ab61c734d25343c768c862d3a8da97fd543a8fe3` (`feat(memory): add
policy-enforcing task wrapper`; local submodule commit, **not pushed**; host
pin/status records local carry policy for `9b4d540` + `007b725` + `3e864ad` +
`6aa1ceb` + `fdfbdc0` + `ab61c73`; upstream push needs explicit authorization).

Upstream implementation:

- Added `agents_kit/memory_task.py`: policy-enforcing wrapper for `mcp`,
  `index`, `reindex-search`, `version`; rebuilds the exact allowlisted/forced
  environment (ignoring ambient path/probe overrides and hostile env), validates
  `FASTEMBED_CACHE_PATH` and isolated probe roots using policy `probe`/`fastembed`
  values, supports policy `agent_root_env`/`binary_candidates`, and exposes the
  read-only configuration CLI `python3 -m agents_kit.memory_task --repo PATH
  --policy FILE <subcommand> [--probe-mode --probe-root DIR]`.
- Extended closed policy schema in `memory_policy.py` for optional
  `agent_root_env` and `binary_candidates`; added upstream
  `tests/test_memory_task.py` (probe/fastembed validation, hostile env
  isolation/forced values/agent root/probe paths, parse_args negatives, module
  CLI subcommands/version mismatch/missing binary/missing policy) and updated
  EN + zh-CN memory docs.

Host migration:

- Deleted `scripts/agents/memory_task.py`; host values live in
  `scripts/agents/memory-env-policy.json` (`agent_root_env:
  POLYORCH_AGENT_ROOT`; `binary_candidates` for `.agents/.pixi` and `.pixi`).
- `.agents/pixi.toml` tasks (`mcp-memory`, `memory-index`,
  `memory-reindex-search`, `memory-version`) stay host entries pointing at
  `python3 -m agents_kit.memory_task --repo .. --policy
  ../scripts/agents/memory-env-policy.json <subcommand>` with
  `PYTHONPATH = "../tools/AgentsKit"` in `task.env`.
- `scripts/agents/mcp_probe.py` imports upstream `agents_kit.memory_task` for
  probe-root validation and invokes version/search-only pre-index through the
  upstream module CLI with explicit repo/policy flags and `PYTHONPATH`.
- `scripts/agents/test_memory_mcp.py` uses upstream `memory_task` APIs with
  explicit `repo_root`/`policy`, asserts the host script is deleted, and asserts
  Pixi tasks point at upstream commands; optional `test_memory_mcp_probe.py`
  continues to pass through upstream descriptor/task paths.
- Updated `docs/governance/memory-mcp-runbook.md` wrapper ownership and command;
  added `scripts/agents/memory_task.py` to `rule_lint.allow_paths` for the
  append-only historical decision citation (same precedent as P3 deleted-script
  citations).
- `docs/governance/agentskit-status.json` updated local carry pin to `ab61c73`
  (`pin_in_remote=false`).

Verification (Linux x86_64, bash 5.0.17):

- Upstream selected suites (`test_memory_task`, `test_memory_policy`,
  `test_memory_descriptor`, `test_memory_integration`, `test_memory_lint`,
  `test_memory_security`): 30 tests OK; upstream self-check `dev.py --repo .
  check --json` rc=0 (`ok=true errors=0 warnings=0`); upstream
  `check-doc-links.py`: OK (links/parity/style).
- Negative proof: planted removal of forced-env application in upstream
  `memory_task.build_env` -> `MemoryTaskTest` failed (`1 != 0`); restored ->
  4 tests OK.
- Host tests: `test_agents.py` 35 OK; `test_mcp_usage_cli.py` 6 OK;
  `test_memory_mcp.py` 11 OK; optional `test_memory_mcp_probe.py` 2 OK;
  host Pixi command form run from `.agents`:
  `PYTHONPATH=../tools/AgentsKit python3 -m agents_kit.memory_task --repo ..
  --policy ../scripts/agents/memory-env-policy.json version` -> exit 0
  (`Basic Memory version: 1.1.0`); `check-agentskit-boundary.py` ok (local
  carry pin `ab61c73` recorded).
- Census: `bash scripts/check.sh --list` remains 38 legs; `check.sh --strict`
  rc=0 `ok=38 skip=0 optional_skip=0 fail=0`; staged/pre-commit/doc gates green.

### P4-4 optional generic memory lint parity verification

No upstream code change was required (AgentsKit `gates/memory.py` and
`memory_lint` config already exist from the upstream-feedback Task 3 batch;
submodule pin remains `ab61c734d25343c768c862d3a8da97fd543a8fe3`).

Policy/parity verification:

- Host policy stays in `.agents/targets.json`: `memory_lint.profile =
  "structured"` with host `allow_ids` `D3`, `D49`, `PIT-84`, `PIT-120`,
  `PIT-199`; `evidence_lint` remains opt-in off by host policy choice (upstream
  supports it; not a declined mechanism). No host memory-lint implementation
  remains under `scripts/` (`MEMORY_*` diagnostics are produced only by upstream
  `agents_kit/gates/memory.py`; host delegates via `agents-cli.py check`).
- Upstream parity covers all host structured checks: duplicate C/D/PIT IDs,
  decision chunk ranges/entry bounds, chunk/INDEX freshness, file/status size
  bounds, local citation resolution with `allow_ids`, optional evidence claims,
  and root-doc memory digest consistency (`MEMORY_*` codes).
- Current host check `python3 tools/AgentsKit/scripts/dev.py --repo . check
  --json`: rc=0, `ok=true errors=0 warnings=8` with `memory findings []`
  (warnings are unrelated role-field/pixi/skill-body advisories).
- Host parity test added: `test_agents.py`
  `test_canonical_targets_and_mcp_schema` locks the host `memory_lint` policy
  values (`profile`/`allow_ids`); new
  `test_memory_lint_parity_and_planted_dangling_is_red` plants an unresolved
  `D999999` reference in `.agents/memorys/status.md` -> `check` rc=1 with
  `MEMORY_DANGLING_REFERENCE`; restoring the file returns rc=0.

Verification (Linux x86_64, bash 5.0.17):

- Upstream selected memory suites (`test_memory_lint`, `test_memory_task`,
  `test_memory_policy`, `test_memory_descriptor`, `test_memory_integration`,
  `test_memory_security`): 30 tests OK; upstream self-check `dev.py --repo .
  check --json`: `ok=true errors=0 warnings=0`; upstream `check-doc-links.py`:
  OK (links/parity/style).
- Negative proof: host planted dangling reference red (`MEMORY_DANGLING_REFERENCE`)
  -> restored green (see test above); upstream `test_memory_lint` covers the
  remaining structured codes with planted violations.
- Host tests: `test_agents.py` 36 tests OK; `test_mcp_usage_cli.py` 6 OK;
  `test_memory_mcp.py` 11 OK; optional `test_memory_mcp_probe.py` 2 OK;
  `check-agentskit-boundary.py` ok (`ab61c73` local carry pin).
- Census: `bash scripts/check.sh --list` remains 38 legs; `check.sh --strict`
  rc=0 `ok=38 skip=0 optional_skip=0 fail=0`; staged/pre-commit/doc gates green.
- Open items: no upstream-declined P4 item; upstream accepted and enabled the
  generic structured memory lint (optional `evidence_lint` stays host-policy off).

### P4-5 phase-end verification

Phase P4 complete locally on Linux x86_64 (bash 5.0.17); memory freshness,
env-policy/descriptor schema, task wrapper and structured memory lint are
upstream Mechanisms with host values/policy remaining in `.agents/` and
`scripts/agents/memory-env-policy.json`. Submodule pin remains
`ab61c734d25343c768c862d3a8da97fd543a8fe3` with local carry policy recorded
(`local_commits_not_on_remote` includes `9b4d540`, `007b725`, `3e864ad`,
`6aa1ceb`, `fdfbdc0`, `ab61c73`; upstream push pending explicit authorization).

- `cargo test --workspace --locked`: rc=0, 67 test binaries, 862 passed,
  0 failed, 0 ignored.
- `bash scripts/check.sh --strict`: rc=0, `mode=strict ok=38 skip=0
  optional_skip=0 fail=0`; `bash scripts/check.sh --list`: 38 legs (census
  unchanged since P1).
- Sync idempotence: `python3 tools/AgentsKit/scripts/dev.py --repo . sync
  --dry-run --diff` rc=0 with no planned changes; `agents-cli.py sync` leaves
  `git status --porcelain` byte-identical (no generated drift).
- Check read-only: `agents-cli.py check` leaves `git status --porcelain`
  identical; `agents-cli.py check --staged` and `sh scripts/hooks/pre-commit`
  rc=0.
- Upstream selected suites (`tests.test_memory_lint tests.test_memory_task
  tests.test_memory_policy tests.test_memory_descriptor
  tests.test_memory_integration tests.test_memory_security tests.test_budget
  tests.test_inventory_quota tests.test_root_docs tests.test_repo_templates
  tests.test_governance_lint tests.test_json_contracts`): 49 tests OK; upstream
  self-check `dev.py --repo . check --json`: `ok=true errors=0 warnings=0`;
  upstream `check-doc-links.py`: OK (links/parity/style).
- Host tests: `test_agents.py` 36 OK; `test_mcp_usage_cli.py` 6 OK;
  `test_memory_mcp.py` 11 OK; optional `test_memory_mcp_probe.py` 2 OK.
- Doc/static gates: `check-docs-links.py`, `check-promises.py`,
  `check-doc-recon.py`, `check-agents-links.py`, `scripts_lint.py` all green;
  `check-agentskit-boundary.py`: ok (local carry pins recorded).
- Residual scan: no active references to deleted P2-P4 host scripts in
  `scripts/agents`, `scripts/check.sh`, `.agents/skills`, `.agents/rules`,
  `.agents/templates`, `.agents/pixi.toml`, `.agents/mcp.json`, root docs, or
  `docs/derived`; only intentional negative-assertion strings in
  `test_memory_mcp.py` (`memory_descriptor.py`/`memory_task.py`) and
  `.agents/targets.json` `rule_lint.allow_paths` historical entries
  (`check-inventory.py`, `check-quotas.py`, `memory_task.py`) remain.
- P4-5 status: complete; ready for P5-1 after explicit authorization.

### P5-1 upstream MCP pin registry schema and lifecycle commands

Upstream AgentsKit change landed locally in `tools/AgentsKit` commit
`dbb7aa4114e9812435054a2eb318cd5cc19ee8bf` (`feat(mcp): add pin registry
schema and lifecycle commands`; local submodule commit, **not pushed**; host
pin/status records local carry policy for `9b4d540` + `007b725` + `3e864ad` +
`6aa1ceb` + `fdfbdc0` + `ab61c73` + `dbb7aa4`; upstream push needs explicit
authorization).

Upstream implementation:

- Added `agents_kit/mcp/lifecycle.py` with the closed `mcp-servers.json` pin
  registry schema: flat object server-name -> pinned spec, `kind` `npm`
  (`pkg`/`bin`/exact `version`) or `pixi` (`pixi_env`/`task`/exact `version`),
  optional `args`/`browser`/`probe_mode`/`headless`/`probe`/`index_task`/
  `description`; unknown fields, empty/`latest` versions and malformed types
  fail closed (exit 2).
- Added upstream MCP lifecycle commands: `mcp pins` (verbatim host registry,
  default `<repo>/scripts/agents/mcp-servers.json`, `--pins PATH` override),
  `mcp setup [--force]` and `mcp sync [--force]` alias (project-local
  provisioning into `.cache/agents-kit/mcp/npm` and state
  `.cache/agents-kit/mcp/install-state.json`, pixi env install, Playwright
  browser install via local CLI, minimal allowlisted child env, no `-g`,
  idempotent/force, missing toolchain SKIP exit 3), and `mcp index` (pinned
  local codegraph binary with PATH fallback, `init` only when `.codegraph`
  absent then `index`, missing binary SKIP exit 3). Updated CLI parser/dispatch
  and EN/zh-CN i18n/help/error lists (`mcp requires one of: ... pins, setup,
  sync, index ...`).
- Host exposure decision recorded in upstream EN/zh-CN
  `docs/12-cli-reference.md`: exposed `list`, `status`, `usage`, `pins`,
  `setup`, `sync`, `index`, `enable`, `disable`; `enable`/`disable` are
  `.agents/mcp.json`-only writes; `setup`/`sync`/`index` are explicit
  provisioning/build writes; `probe` and `launch` are helper protocols/gates,
  not `mcp` CLI actions.
- Added upstream `tests/test_mcp_lifecycle.py` (pin schema valid/invalid matrix
  + default path; pins verbatim/missing; setup/sync idempotent/force/clean env/
  no `-g`/project-local prefix; missing toolchain SKIP 3; invalid registry exit
  2; index init/index/later index/SKIP 3; EN/zh-CN help and missing-action error).

Host state: host `scripts/agents/mcp_cli.py` and `mcp-servers.json` unchanged
until P5-4 switch; host pin/status updated to `dbb7aa4` (`pin_in_remote=false`).

Verification (Linux x86_64, bash 5.0.17):

- Upstream selected CLI/MCP suites (`test_mcp_lifecycle tests.test_mcp
  tests.test_mcp_usage_cli tests.test_mcp_migration tests.test_json_contracts`):
  68 tests OK; upstream self-check `dev.py --repo . check --json`: `ok=true
  errors=0 warnings=0`; upstream `check-doc-links.py`: OK (links/parity/style).
  Known environmental baseline `tests.test_cli` worktree failures (old host
  git lacks `worktree list -z`) remain unrelated.
- Negative proof: planted `-g` into upstream npm install argv ->
  `LifecycleCliTest.test_setup_and_sync_idempotent_force_clean_env_and_skip`
  failed (`1 != 0`); restored -> OK.
- Host CLI smoke: `tools/AgentsKit/scripts/dev.py --repo . mcp --help` lists
  new actions; `mcp pins` rc=0 and output byte-identical to
  `scripts/agents/mcp-servers.json`.
- Host tests: `test_agents.py` 36 OK; `test_mcp_usage_cli.py` 6 OK;
  `test_memory_mcp.py` 11 OK; `check-agentskit-boundary.py` ok; `check.sh
  --strict` rc=0 `ok=38 skip=0 optional_skip=0 fail=0`; doc gates/scripts-lint
  green; working tree clean before close-out.

### P5-2 upstream project-local provisioning hardening

Upstream AgentsKit change landed locally in `tools/AgentsKit` commit
`cb3b2238e68b769c36f6f951919c744572c2f606` (`feat(mcp): harden lifecycle
provisioning safety`; local submodule commit, **not pushed**; host pin/status
records local carry policy for all prior local commits + `cb3b223`; upstream
push needs explicit authorization).

Upstream hardening:

- Pin registry rejects non-token values in server names/`pkg`/`bin`/`version`/
  `pixi_env`/`task` (whitespace, control characters, leading `-`) in addition
  to unknown fields/`latest`/empty version/type errors; `npm install` now passes
  an explicit `--` before the package spec so specs cannot be parsed as flags.
- Minimal child env allowlist expanded only with platform-neutral runtime keys
  (TEMP/TMP/SYSTEMROOT/WINDIR/COMSPEC/PATHEXT) while still dropping ambient
  secrets; documented exact allowlist and atomically written install state
  schema (`{"schema":1,"servers":{...}}` at
  `.cache/agents-kit/mcp/install-state.json`); corrupt state is ignored and
  reprovisioned.
- Added upstream tests for no `-g`/`--global`, project-local prefix, `--`
  guard, clean env on npm/pixi/Playwright child processes, mixed ready+missing
  toolchain SKIP exit 3 parity, install-state schema/path/corrupt recovery, pin
  token rejection, and proof that read-only commands (`pins`/`list`/`status`)
  and `index` never invoke npm/pixi. Updated EN + zh-CN CLI reference docs.

Verification (Linux x86_64, bash 5.0.17):

- Upstream `tests.test_mcp_lifecycle`: 9 tests OK; selected CLI/MCP suites
  (`test_mcp_lifecycle tests.test_mcp tests.test_mcp_usage_cli
  tests.test_mcp_migration tests.test_json_contracts`): 70 tests OK; upstream
  self-check `dev.py --repo . check --json`: `ok=true errors=0 warnings=0`;
  upstream `check-doc-links.py`: OK (links/parity/style).
- Negative proof: planted ambient-env leak (`env = dict(os.environ)`) in
  upstream `_clean_env` -> clean-env setup test failed (`1 != 0`); restored ->
  OK.
- Host tests: `test_agents.py` 36 OK; `test_mcp_usage_cli.py` 6 OK;
  `check-agentskit-boundary.py` ok (local carry pin `cb3b223`); `check.sh
  --strict` rc=0 `ok=38 skip=0 optional_skip=0 fail=0`; doc gates/scripts-lint
  green.

### P5-3 upstream offline launcher, probe helper and materialization

Upstream AgentsKit change landed locally in `tools/AgentsKit` commit
`08b8e28a53a4650346c97d71189a4587adb95156` (`feat(mcp): add offline launcher,
probe helper and sync materialization`; local submodule commit, **not pushed**;
host pin/status records local carry policy for all prior local commits +
`08b8e28`; upstream push needs explicit authorization).

Upstream implementation:

- Launcher (`templates/mcp-launch.py.tmpl`, regenerated self-hosted
  `scripts/agents/mcp-launch.py`): offline by default (`allow_fetch` default
  false in config/resolve/template; `AGENTS_KIT_MCP_OFFLINE=1` still forces
  offline); npm servers prefer project-local
  `.cache/agents-kit/mcp/npm/node_modules/.bin/<bin>` installs, otherwise
  offline preflight (`npm exec --offline` + `npx --offline --yes`) with clear
  failure and no implicit fetch/install; pixi uses `pixi run --as-is`; prepends
  repo pixi-env `bin` dirs (node/npm/npx/pixi discovery), uses
  `.agents/pixi.toml` manifest when present, sets
  `POLYORCH_AGENT_ROOT`/`AGENTS_KIT_AGENT_ROOT`; `--probe-mode --probe-root`
  only allowed for the derived memory server with private temp-root validation
  (pairing/mode/owner/symlink checks); catalogs include serena/memory entries.
- Probe helper (`agents_kit/mcp/probe.py`, module CLI, not an `mcp` action):
  generic JSON-RPC initialize/tools/list smoke probe plus playwright
  browser_navigate snapshot; memory probe validates probe root, exact 11-tool
  read-only allowlist, hidden `bm_write` rejection and text search sentinel,
  with optional `--memory-policy` descriptor/version/reindex checks; exit
  0/3/1/2 success/SKIP/fail/usage semantics.
- Materialization: `agents-kit sync --launchers` renders kit-managed launcher
  files into an already-initialized repo without running `init`
  (`--dry-run`/`--diff` supported; plain `sync` unchanged). Existing
  kit-generated launchers are updated; non-kit files (for example host-custom
  launchers) raise a fail-closed collision error (exit 2) with zero writes.
  Self-hosted launcher files/`kit.lock`/`mcp.local.json.example` refreshed;
  EN/zh-CN docs (README/MANUAL/PROTOCOL/docs 03/05/12/13/14) updated for
  offline default, discovery/agent root/probe protocol and materialization.
- Name-collision resolution and D66 ruling 3 preconditions discharged
  explicitly: (1) upstream owns launcher/probe/provisioning mechanisms with
  parity tests; (2) host launcher files (`scripts/agents/mcp-launch.sh` etc.)
  are still used until P5-4/P5-5 and are never overwritten — `sync --launchers`
  fails closed on the host custom file; (3) materialization is explicit
  `sync --launchers` on an already-initialized repo, never `agents-kit init`;
  (4) P5-5 will delete the host launcher/wrapper/probe scripts, then materialize
  upstream launchers at the same paths and switch host config/data accordingly.
- Added upstream `tests/test_mcp_launcher.py` and `tests/test_mcp_probe.py`
  (offline local-prefix launch/no-fetch, repo pixi-env node discovery,
  pixi serena manifest + `POLYORCH_AGENT_ROOT`, probe protocol negative/positive
  roots, probe validator/generic/memory/skip/usage, sync `--launchers`
  idempotent/dry-run/collision zero-write); updated `tests/test_mcp.py` for the
  offline default.

Verification (Linux x86_64, bash 5.0.17):

- Upstream selected suites (`test_mcp_launcher test_mcp_probe
  test_mcp_lifecycle test_mcp test_mcp_usage_cli test_mcp_migration
  test_mcp_guidance test_memory_command test_json_contracts`): 88 tests OK;
  upstream self-check `dev.py --repo . check --json`: `ok=true errors=0
  warnings=0`; upstream `check-doc-links.py`: OK (links/parity/style).
  Known environmental baselines: old host git lacks `worktree list -z` (test_cli
  worktree tests) and umask 0002 leaves 0664 modes in two mode-only upstream
  tests (`test_upgrade`/`test_packs_adapters`).
- Negative proof: planted removal of the non-kit launcher collision guard in
  upstream `services/sync.py` -> `test_sync_launchers_materializes_idempotently_and_refuses_collision`
  failed (`1 != 0`); restored -> OK. Default-offline launcher test proves no
  `npx --yes`/fetch invocation without explicit `allow_fetch: true`.
- Host tests: `test_agents.py` 36 OK; `test_mcp_usage_cli.py` 6 OK;
  `test_memory_mcp.py` 11 OK; `check-agentskit-boundary.py` ok (local carry pin
  `08b8e28`); `check.sh --strict` rc=0 `ok=38 skip=0 optional_skip=0 fail=0`;
  doc gates/scripts-lint green.

### P5-4 host MCP commands switch to forwarded calls

Upstream AgentsKit change landed locally in `tools/AgentsKit` commit
`70a5699ddd7b3f0ec1f0989f9eea7d1f9298ed3a` (`feat(mcp): include pin registry
state in mcp status`; local submodule commit, **not pushed**):
`mcp status [--json] [--pins PATH]` now includes a `pins` section
(`registry`, `toolchain {npm,pixi}`, per-server pin/resolution/browser or pixi
env state, canonical `.agents/mcp.json` enabled names) plus human
`[mcp] registry/toolchain/<server>/canonical` lines when the pin registry exists
(default `scripts/agents/mcp-servers.json`; missing default omits `pins`,
missing explicit `--pins` exits 2); `collect_pin_status` exported from
`agents_kit/mcp/lifecycle.py`; EN/zh-CN CLI docs and lifecycle tests updated.

Host switch:

- Replaced host lifecycle implementation in `scripts/agents/mcp_cli.py` with a
  thin forwarding entrypoint to the pinned AgentsKit helper for
  `list | status | pins | setup [--force] | sync [--force] | index |
  usage | enable <name> | disable <name>` (default `status`, unknown exit 2;
  no args default status). Removed duplicated host provisioning/status/index
  implementation; version pins (`scripts/agents/mcp-servers.json`) and
  `.agents/mcp.json` launcher/config data stay host-owned.
- Host guard extended to MCP entrypoint: read commands (`list/status/pins/usage`)
  fail closed offline on missing helper/pin mismatch; write commands
  (`setup/sync/index/enable/disable`) auto-initialize a missing submodule and
  accept host `--fetch` (stripped before forwarding); read `--fetch` exits 2;
  `POLYORCH_AGENTSKIT_DEV` is test-only with `AGENTS_KIT_FORBID_DEV=1` refusal.
  `mcp usage` keeps its frozen thin-forwarder contract (missing/invalid helper
  fixed exit 1 message even with JSON/help, upstream exit codes/help propagated).
- Host exposure per P5-1 ruling realized: `list/status/usage/pins/setup/sync/index/
  enable/disable`; `probe` remains the external check leg (host `mcp_probe.py`
  until P5-5) and is not a CLI action.
- Updated `polyorch.sh` help, `README.md`/`README_zh.md` command list,
  `docs/governance/memory-mcp-runbook.md` forwarded-command/guard/status section,
  and `scripts/check-entry.sh` (`mcp -h` 0, `mcp __unknown_mcp_sub__` 2 alongside
  `mcp status` 0).
- Migrated/extended `scripts/agents/test_mcp_usage_cli.py`: status pin-state
  human/JSON oracle, `mcp pins` verbatim, forwarded argv contract for all
  lifecycle commands, `--fetch` write stripping/read rejection, temp-repo guard
  pin-mismatch/missing-marker/write-auto-init/dev-override-refusal negative
  proofs, frozen usage/missing-helper/PTY tests retained.

Verification (Linux x86_64, bash 5.0.17):

- Upstream selected suites (`test_mcp_lifecycle test_mcp_launcher test_mcp_probe
  test_mcp test_mcp_usage_cli test_mcp_migration test_mcp_guidance
  test_memory_command test_json_contracts`): 89 tests OK; upstream self-check
  `dev.py --repo . check --json`: `ok=true errors=0 warnings=0`; upstream
  `check-doc-links.py`: OK (links/parity/style).
- Host smoke: `./polyorch.sh mcp status` and `status --json` show pins/toolchain/
  canonical `.agents/mcp.json`; `mcp pins` output byte-identical to host pin data.
- Host tests: `test_agents.py` 36 OK; `test_mcp_usage_cli.py` 8 OK;
  `test_memory_mcp.py` 11 OK; optional `test_memory_mcp_probe.py` 2 OK;
  `check-agentskit-boundary.py` ok (local carry pin `70a5699`); `check.sh
  --strict` rc=0 `ok=38 skip=0 optional_skip=0 fail=0`; doc gates/scripts-lint
  green. Working tree clean before close-out.

### P5-5 host MCP launcher/probe retirement and upstream materialization

Upstream AgentsKit fix landed locally in `tools/AgentsKit` commit
`b8826d1a3399b088ba1da01233b64e13b9e777d5` (`fix(mcp): account for planned
launchers in sync eligibility`; local submodule commit, **not pushed**):
`sync --launchers` passes planned launcher paths into `prepare_sync_mcp` so
launcher eligibility/router guidance is populated while materializing launchers
in one pass; test asserts `AGENTS.md` guidance remains populated.

Host retirement and switch:

- Deleted host `scripts/agents/mcp_cli.py`, `scripts/agents/mcp_probe.py`,
  `scripts/agents/mcp-launch.sh`, `scripts/agents/mcp-serve.mjs`,
  `scripts/agents/serena-launch.sh`; MCP thin forwarding/guard now lives in
  `scripts/agents/agents-cli.py mcp` (frozen `mcp usage` contract and
  read/write/--fetch guard preserved); `polyorch.sh mcp` and `.agents/pixi.toml`
  `mcp` task point at `agents-cli.py mcp`.
- `.agents/mcp.json` built-ins use plain catalog selection (`enabled: true`;
  launcher `scripts/agents/mcp-launch.sh`), removing host `bash ...mcp-serve`
  overrides; `.agents/targets.json` `memory.command` invokes the upstream
  `memory_task` policy wrapper via `env PYTHONPATH=tools/AgentsKit python3 -m
  agents_kit.memory_task --repo . --policy scripts/agents/memory-env-policy.json mcp`;
  `.agents/pixi.toml` serena task invokes `serena start-mcp-server ... --project ..`
  directly (no host `serena-launch.sh`).
- `agents-cli.py sync` forwards `--launchers`; deleted host launchers were
  materialized as upstream kit-generated `scripts/agents/mcp-launch.py/.sh/.cmd`
  and `.mcp.json`/`.opencode/opencode.json`/`AGENTS.md`/context budget
  regenerated via sync. `.gitignore` legacy `.npm-prefix` line removed; local
  untracked package cache moved to `.cache/agents-kit/mcp/npm` (new upstream
  project-local path); `.agents/rules/common/security.md` toolchain-tracked
  check now targets `.cache/agents-kit/mcp`; `.agents/skills/browser-testing`
  setup hint points at `./polyorch.sh mcp setup`.
- `scripts/check.sh` `mcp-probe` leg checks new
  `.cache/agents-kit/mcp/npm/...` paths and invokes upstream
  `python3 -m agents_kit.mcp.probe --repo "$PWD" --memory-policy ... --server`
  (no host probe script); `scripts/check-entry.sh` passes with forwarded MCP
  commands; runbook updated for upstream launcher/probe/memory command.
- Boundary gate: recorded explicit `allowed_generated_template_outputs` for
  kit-materialized `scripts/agents/mcp-launch.py/.sh/.cmd` (MIT confirmed;
  generated by `sync --launchers`, not hand copies); gate self-test still
  rejects arbitrary pack/template copies elsewhere.
- Tests migrated: `test_memory_mcp.py` imports upstream
  `agents_kit.mcp.probe` validator and asserts retired host files + materialized
  launcher headers; `test_memory_mcp_probe.py` invokes upstream probe module;
  `test_agents.py` schema assertions updated for plain catalog selection;
  `test_mcp_usage_cli.py` exercises `agents-cli.py mcp` forwarding/usage/guard.

Verification (Linux x86_64, bash 5.0.17):

- Upstream selected suites (`test_mcp_lifecycle test_mcp_launcher test_mcp_probe
  test_mcp test_mcp_usage_cli test_mcp_migration test_mcp_guidance
  test_memory_command test_json_contracts`): 89 tests OK; upstream self-check
  `dev.py --repo . check --json`: `ok=true errors=0 warnings=0`; upstream
  `check-doc-links.py`: OK.
- Host tests: `test_agents.py` 36 OK; `test_mcp_usage_cli.py` 8 OK;
  `test_memory_mcp.py` 11 OK; optional `test_memory_mcp_probe.py` 2 OK;
  `check-entry.sh` rc=0; `check-agentskit-boundary.py --self-test` +
  main ok (carry pin `b8826d1`); `check.sh --strict` rc=0 `ok=38 skip=0
  optional_skip=0 fail=0` (mcp-probe leg exercised upstream probe); sync
  idempotent; check read-only/staged/pre-commit/doc gates/scripts-lint green.
- Residual scan: active code/docs reference only intentional test assertions for
  retired script names and append-only historical memory text.

### P5-6 final shrink, close-out and final verification

Final host shrink:

- Deleted `scripts/agents/agent_common.py` (no runtime callers remained; old
  canonical-guard test replaced by `test_host_agent_layer_is_thin_forwarding_and_data_only`),
  removed its `skill_lint.allow_paths` entry and generic skill reference.
- Final `scripts/agents/` inventory: `agents-cli.py` (thin forwarding + guard),
  `check-manifest.py` (host product policy), `mcp-servers.json` and
  `memory-env-policy.json` (host data/policy), materialized upstream launcher
  outputs `mcp-launch.py`/`mcp-launch.sh`/`mcp-launch.cmd`, and retained host
  tests `test_agents.py`, `test_mcp_usage_cli.py`, `test_memory_mcp.py`,
  `test_memory_mcp_probe.py`. No duplicated mechanism implementations remain.
- Updated `.agents/memorys/decisions.md` with D106 and regenerated
  `decisions/INDEX.md`; updated `.agents/memorys/status.md` (within 7,994 B <
  8,000 B budget; decision/status/memory digest and `CONTEXT-BUDGET.md` synced);
  updated `docs/plans/agentskit-absorption/PLAN.md`, `docs/plans/README.md`,
  and `docs/governance/agentskit-status.json` (final pin `b8826d1`, 11 local
  commits carry policy, pending upstream push open item, generated-output
  allowlist note).
- Safety negative proofs retained and re-run: no global install/project-local
  prefix/clean env/no `-g`/SKIP exit 3 (upstream `test_mcp_lifecycle`), offline
  default/no fetch/probe protocol (upstream `test_mcp_launcher`/`test_mcp_probe`),
  pin mismatch/missing marker/read `--fetch`/dev-override refusal
  (`test_mcp_usage_cli`), retired host files + materialized launcher headers
  (`test_memory_mcp.py`), boundary gate self-test + generated-output exception.

Final verification (Linux x86_64, bash 5.0.17, 2026-12-31):

- `cargo test --workspace --locked`: rc=0, 67 binaries, 862 passed, 0 failed,
  0 ignored.
- `bash scripts/check.sh --strict`: rc=0 `mode=strict ok=38 skip=0
  optional_skip=0 fail=0`; `bash scripts/check.sh --list`: 38 legs (unchanged).
- Host tests: `test_agents.py` 36 OK; `test_mcp_usage_cli.py` 8 OK;
  `test_memory_mcp.py` 11 OK; optional `test_memory_mcp_probe.py` 2 OK;
  `check-entry.sh` rc=0; `check-agentskit-boundary.py --self-test` + main ok.
- Upstream selected suites (`test_mcp_*`, memory_task/policy/descriptor/lint,
  budget/inventory_quota/root_docs/repo_templates/governance_lint/
  json_contracts): 124 tests OK; upstream self-check `dev.py --repo . check
  --json`: `ok=true errors=0 warnings=0`; upstream `check-doc-links.py`: OK.
- Sync idempotent (`agents-cli.py sync` no changes; status snapshot identical);
  `agents-cli.py check` read-only (status snapshot identical); staged check,
  pre-commit hook, doc gates (`check-docs-links`/`check-promises`/`check-doc-recon`/
  `check-agents-links`/`scripts-lint`) green.
- Residual scan: only intentional negative-assertion strings in host tests and
  historical `.agents/targets.json` `rule_lint.allow_paths` entries remain.
- Close-out status: P1-P5 complete locally; upstream 11 local commits not
  pushed (`pin_in_remote=false`, carry policy approved); no host push/tag/release.


### Post-close-out compatibility fixes (2026-12-31)

Follow-up fixes after MCP usage review:

- Upstream `tools/AgentsKit` commit `a2d6c2e0a482e34c1793f799300a226682e9b56c`
  (`fix(mcp): support .agents pixi manifests and repo-env tool probes`):
  pixi eligibility now prefers `.agents/pixi.toml` (host MCP manifest) over a
  root product `pixi.toml` lacking the MCP env/task, eliminating the
  `MCP_PIXI_TASK_MISSING` warning and restoring `local-serena` in the generated
  MCP router; `probe_dependency`/`mcp status`/`doctor` discover `node`/`pixi`
  in repo pixi-env `bin` directories like the launcher does, so codegraph and
  playwright truthfully report available.
- Host state refreshed: `./polyorch.sh mcp setup` -> 4/4 ready (project-local
  npm prefix `.cache/agents-kit/mcp/npm`, new `install-state.json` schema,
  pixi envs at pin); `agents sync` + `memory-index` rebuilt the Basic Memory
  index and real `bm_search` now returns scored results (previously failed
  ~75% with project-resolution errors).
- Token-adoption guidance strengthened in
  `.agents/rules/common/tool-routing.md` (token-saving triggers for
  codegraph/memory/playwright and index-failure fallback) and runbook cache
  recovery note; `AGENTS.md` regenerated with `local-serena` router guidance;
  host pin/status updated to `a2d6c2e` local carry.
