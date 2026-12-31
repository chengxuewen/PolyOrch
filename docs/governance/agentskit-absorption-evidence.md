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

Environment-blocked on this host (not caused by the plan changes; files under
test were not modified by P1):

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

P1-4 status: plan/documentation and available local checks green; full strict
gate and Rust workspace tests remain environment-blocked on this macOS host and
must be re-run on a supported Linux host (bash >=4, Linux x64) before claiming
P1 complete end-to-end.
