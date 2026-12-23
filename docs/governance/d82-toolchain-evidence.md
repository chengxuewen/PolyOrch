# D82 Toolchain, Environment, and Package Manager Evidence (2026-12-23)

> Local verification record for `docs/plans/d82-toolchain-management/PLAN.md` (D82).
> All results below were observed on branch `next`; no remote push, public release,
> or remote CI claim is made. Known limits: Linux x64 only; release smoke uses a local
> built archive with pinned fixture/bundled pixi; real local builds used the pinned
> pixi 0.87.0 host binary at `/tmp/opencode/pixi087/pixi` for lock acquisition and
> clean-env verification; platform runners remain deferred.

## Implementation Commits (Tasks 1-6)

- `79fdb5b` feat(env): add env binding override and clean activation env
- `0ccdb7b` fix(env): scope activation and validate startup env override
- `f6d0b51` feat(doctor): expose environment bindings and tool checks
- `0a8ff81` test(doctor): cover bundled pixi and bound tool lookup
- `5c3990d` feat(node): add explicit package manager selector
- `65b452e` fix(node): harden lock discovery and validation
- `09a8ab3` feat(env): retain in-prefix activation path and dotnet vars
- `da52c2f` feat(env): default root and tutorial workspaces to pixi
- `89773d7` fix(platform): accept three-part glibc and provider libstdcxx
- `ab95ff1` feat(release): bundle pinned pixi binary
- Task 6 commits: `feat(tui): show environment and tool bindings`,
  `docs(d82): record toolchain evidence`

## Real Local Build Evidence (Task 4)

- Root workspace self build (`target/debug/polyorch build target:self --json`,
  `PATH=/tmp/opencode/pixi087:$HOME/.cargo/bin:$PATH`): exit 0, `runFinished`
  `status=success`, `counts.tasks=1`, `diagnostics=[]`.
- Tutorial workspace copy (`/tmp/opencode/d82-tut-ws`) with committed
  `pixi.toml`/`pixi.lock` and `provider = "pixi"`:
  - `build` succeeded for all six targets: `cpp` (artifact `polyglot_cpp`, glibc_min
    `2.2.5`, libstdcxx_min `GLIBCXX_3.4.32`), `dotnet` (`TutorialApp`), `node_js`
    (stdout `polyglot-node-js: 5`), `node_ts` (stdout `@polyglot/ts-core test: ok`),
    `python` (wheel `polyglot_python_example-0.1.0-py3-none-any.whl`), `rust`
    (`polyglot_rust`, glibc_min `2.28`).
  - `test` succeeded for all six targets (including pytest via clean pixi env and
    dotnet/node tests). Logs: `/tmp/opencode/t4-build-*.log`,
    `/tmp/opencode/t4-test-*.log`, `/tmp/opencode/t4-root-real.log`.
- A1/A2 gate fixes verified: `binutils = "*"` in root/tutorial `pixi.toml`;
  activation retains only in-prefix PATH entries plus `DOTNET_*` (excluding
  `_CONDA_BACKUP_*`) and `CARGO_TARGET_*_LINKER`; three-part `glibc_min` accepted;
  provider-prefix `lib/libstdc++.so.6` used for artifact checks; tutorial Python
  `pyproject.toml` src discovery + dev pytest with regenerated `uv.lock`.

## Release Smoke Evidence (Task 5)

- `python3 scripts/ci/check-release-metadata.py --self-test` -> PASS (covers archive
  pixi executable bit, bundledTools digest/entry, missing pixi negatives).
- `python3 scripts/ci/dependency_license_manifest.py --self-test` -> PASS (bundled
  Pixi notice/manifest negatives).
- `bash scripts/ci/test-release.sh` -> PASS (archive/checksum/clean-tag/version/
  malicious proofs; fake pixi fixture).
- `bash scripts/ci/test-release-smoke.sh` -> PASS: `build-release.sh` staged pinned
  pixi 0.87.0 (archive sha256 `8b101f60...`) beside `polyorch`, metadata
  `bundledTools.pixi` matched pin, minimal rootfs smoke passed (`--version`/`init`/
  `doctor`/`graph`/error path; doctor `pixi` check status `ok` with `bundled `
  detail), old-glibc smoke passed (bullseye, GLIBC baseline 2.30). Logs:
  `/tmp/opencode/test-release.log`, `/tmp/opencode/test-release-smoke2.log`.

## Final Verification Commands and Counts

- `cargo fmt --all -- --check` -> PASS (touched files formatted).
- `cargo clippy --workspace --all-targets --locked -- -D warnings` -> PASS.
- `cargo test --workspace --locked` -> rc=0 (50 result groups, 430 passed, 0
  failed, 0 ignored, incl. new D82 env/doctor/node/pixi/TUI suites; `tui_exec` PTY
  54 passed including `tty_fullscreen_environment_nodes_and_active_env`).
- Six local lanes (`bash scripts/ci/run-lane.sh {fast,msrv,integration,security,
  system,perf}`) -> PASS.
- `bash scripts/check.sh --strict` -> ok=38 skip=0 optional_skip=0 fail=0.
- `python3 scripts/check-docs-links.py`, `scripts/ci/check-doc-examples.py`,
  `scripts/ci/validate-schemas.py` (6 schema/85 fixtures/7 JSON),
  `scripts/ci/check-schema-golden.py`, `scripts/ci/check-diagnostics.py` (122 codes)
  -> PASS.
- `bash scripts/check-entry.sh --self-test && bash scripts/check-entry.sh` -> PASS
  (`tui --env dev` passthrough, value not rewritten, help markers).
- `python3 scripts/context-budget-check.py --write` -> PASS; byte counts:
  `.agents/memorys/status.md` 7226/8000, `AGENTS.md` 16336/16384,
  instructions 52954/65536.
- `python3 scripts/agents/agents-cli.py check` -> PASS (generated layers synced).

## A1-A8 Acceptance Mapping

- **A1 `--env` and active provider selection:** `tests/d82_env.rs` (unknown/conflict
  exit 2, active-only materialization, frozen active-env with activation cache) —
  PASS. `--env` is in wrapper value-flag skip list and child args forwarding.
- **A2 clean target env + activation:** provider/unit tests for fake
  pixi/conda activation, clean PATH without host fallback, in-prefix PATH,
  `DOTNET_*`, `CARGO_TARGET_*_LINKER`, deps merge, missing-tool failure — PASS.
- **A3 doctor/query metadata:** `tests/d82_doctor.rs` (bundled sibling, bound PATH
  version probe, host fallback, conda, wildcard compiler, deps metadata, TUI no
  probes), `list`/`describe` additive fields, query schema/golden — PASS.
- **A4 Node package manager:** config/schema validation, pnpm/npm/yarn lock and
  command fixtures, locked/frozen, no auto-detection, yarn strict members,
  shrinkwrap precedence, selected-lock digest — PASS.
- **A5 pixi workspaces:** root/tutorial `pixi.toml`/`pixi.lock` (lockfile v7,
  pixi 0.87.0), defaults pixi, bootstrap unchanged, `d82_pixi_workspaces`, real
  six-target + root self build — PASS.
- **A6 bundled pixi release:** pins (`pixi 0.87.0`, BSD-3-Clause), sibling-first
  resolver, doctor bundled check, `build-release.sh --pixi`/download verification,
  release metadata `bundledTools` + archive checks, notices/checksum manifest,
  minimal-rootfs/old-glibc smoke — PASS.
- **A7 TUI config display:** `tui_fullscreen::tests` + `tests/tui_exec.rs` +
  `tests/tui_view.rs`: outline sections/counts/empty `-`, filter by provider,
  config details, disabled actions, active marker, atomic refresh, PTY
  `tty_fullscreen_environment_nodes_and_active_env`, no state writes, docs markers,
  forbidden-claims contract — PASS.
- **A8 docs/gates/evidence:** D82 docs updated, D82 decision addendum, this evidence
  file with A1-A8 + 30 planted red/green proofs, fmt/clippy/workspace tests/six
  lanes/38-leg check.sh/docs/schema/golden/budget gates — PASS.

## Planted-Mutation Negative Proofs (30/30 observed red then reverted green)

Each proof planted exactly one defect in a file, ran the named check to observe red
(non-zero exit), restored the file byte-for-byte, and reran the same check to observe
green (exit 0). Script: `/tmp/opencode/run_proofs.py`; full log:
`/tmp/opencode/d82-negative-proofs.log`; summary: `/tmp/opencode/d82-proof-summary.txt`.

| # | Planted defect | Check (red rc -> green rc) |
|---|---|---|
| 1 | Omit `--env` unknown-binding validation | `d82_env unknown_env_override_is_rejected_everywhere_and_env_show_conflicts` (101 -> 0) |
| 2 | Append host PATH in target clean env | `d82_env env_override_selects_only_active_env_and_clean_target_env` (101 -> 0) |
| 3 | Drop pixi activation env from outcome | `polyorch-providers pixi_provider activation_shell_hook_filters_env_writes_cache_and_frozen_never_invokes` (101 -> 0) |
| 4 | Ignore active env in frozen provider check | `d82_env frozen_uses_only_active_env_and_activation_cache_without_tool_invocation` (101 -> 0) |
| 5 | Doctor checks host tool instead of bound env | `d82_doctor doctor_checks_tools_inside_bound_pixi_prefix_not_host_path` (101 -> 0) |
| 6 | Omit CMake C++ compiler check | `d82_doctor doctor_checks_tools_inside_bound_pixi_prefix_not_host_path` (101 -> 0) |
| 7 | Accept non-node `package_manager` target | `config_parser node_package_manager_validation` (101 -> 0) |
| 8 | Ignore npm lock validation | `language_adapters node_package_manager_rejects_bad_and_mismatched_locks_without_autodetect` (101 -> 0) |
| 9 | Auto-detect pnpm lock despite npm selector | `language_adapters node_package_manager_selector_locks_and_commands` (101 -> 0) |
| 10 | Revert tutorial env to `system` | `d82_pixi_workspaces default_root_and_tutorial_configs_use_pixi_with_committed_locks` (101 -> 0) |
| 11 | Keep root env on `system` | `d82_pixi_workspaces default_root_and_tutorial_configs_use_pixi_with_committed_locks` (101 -> 0) |
| 12 | Omit pixi from release archive | `bash scripts/ci/test-release.sh` (1 -> 0) |
| 13 | Release metadata accepts non-executable pixi | `check-release-metadata.py --self-test` (1 -> 0) |
| 14 | Sibling pixi resolution skips bundled sibling | `t1b4_contract bundled_pixi_sibling_wins_over_host_path_and_falls_back` (101 -> 0) |
| 15 | TUI hides Environments section | `polyorch workspace_model_includes_env_deps_exec_sections_and_doctor_metadata` (101 -> 0) |
| 16 | TUI config details omit provider | `polyorch config_node_details_show_provider_manifest_lock_active_and_hints` (101 -> 0) |
| 17 | Config node executes target action | `polyorch config_nodes_ignore_target_actions_and_palette_marks_disabled` (101 -> 0) |
| 18 | Refresh clears filter/selection state | `polyorch refresh_atomically_swaps_doctor_and_config_rows_without_state_writes` (101 -> 0) |
| 19 | TUI doctor triggers subprocess probes | `d82_doctor doctor_no_subprocess_probes_in_tui_mode` (101 -> 0) |
| 20 | TUI writes `polyorch.lock` on refresh | `tui_exec tty_fullscreen_filter_refresh_tasks` (101 -> 0) |
| 21 | Remove docs marker `Environments (` | `tui_view tui_contract_docs_match_implemented_markers` (101 -> 0) |
| 22 | Add forbidden `--offline` claim to docs | `tui_view docs_no_forbidden_d82_claims` (101 -> 0) |
| 23 | Advertise `provider = "pip"` | `tui_view docs_no_forbidden_d82_claims` (101 -> 0) |
| 24 | Drop `--env` from child args | `polyorch child_args_forwards_env_override` (101 -> 0) |
| 25 | Overflow `status.md` budget | `context-budget-check.py` (1 -> 0) |
| 26 | Omit Pixi entry in third-party notices | `dependency_license_manifest.py` (1 -> 0) |
| 27 | Accept wrong `bundledTools.pixi.sha256` | `check-release-metadata.py --self-test` (1 -> 0) |
| 28 | Accept missing `pixi` in archive validation | `check-release-metadata.py --self-test` (1 -> 0) |
| 29 | Disable bundled pixi sibling resolution | `d82_doctor doctor_reports_bundled_pixi_sibling_executable` (101 -> 0) |
| 30 | Drop `--env` from wrapper value-flag skip list | `bash scripts/check-entry.sh` (1 -> 0) |

## Review Disposition

Fresh-context review of Tasks 4-6 and the whole-branch review are recorded below
after execution; any Blocking/High findings are fixed before marking D82 complete.
