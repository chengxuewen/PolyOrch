# vcpkg/Conan Tooling and Toolchain Integration Implementation Plan

> Note: `examples/cpp-deps` was later renamed to `examples/dependencies/`; commands below preserve the original path.

> **For agentic workers:** REQUIRED SUB-SKILL: Use parallel-subagent-delivery (recommended, for multi-task dispatch) or executing-plans (inline) to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Integrate managed vcpkg tooling, explicit system/Pixi toolchain selection for vcpkg and Conan, lifecycle initialization/verification, and CLI/TUI visibility without implicit fallback.

**Architecture:** Add optional `toolchain`/`tool`/`tool_version`/`conan_home` fields to `[deps.<id>]` plus `defaults.toolchain`, materialize the selected env binding before dependency providers, and pass its env delta into provider contexts. Extend `polyorch tool` with a pinned multi-artifact vcpkg bundle; add `polyorch deps install` to prewarm/init/verify managed tools, Pixi envs, Conan homes, and dependency prefixes. Propagate the same metadata into doctor JSON and read-only TUI Details/Actions.

**Tech Stack:** Rust 2021/MSRV 1.85, existing `polyorch-providers`, `polyorch-cli`, `polyorch-config`, `polyorch-lock`, `FsRoot`/`extract_tar_gz`, `ratatui 0.29`/`crossterm 0.28.1`; no new crate.

**Spec:** [`./DESIGN.md`](./DESIGN.md) (D94 adopted; CLI/TUI walkthrough A/A/A resolved 2026-12-25).

> **Partially superseded by D95** for dependency state layout/fingerprints,
> materialization scope, and TUI session switching; see
> [`../deps-toolchain-revision/PLAN.md`](../deps-toolchain-revision/PLAN.md).
>
> **Status: implemented locally 2026-12-25 (Tasks 1-7; historical plan; evidence in
> [`../../governance/deps-toolchain-evidence.md`](../../governance/deps-toolchain-evidence.md)).
> CLI/TUI questions resolved A/A/A in DESIGN §7; Task 6 used read-only TUI display,
> launch-flag switching, `deps.install`/`deps.verify` actions only, and Conan
> auto-profile strategy A; partially superseded by D95.**

## Global Constraints

- Branch `next`; no push/public release/remote CI claim; commits use `git commit -s` and C9 shape; all artifacts English (C4).
- Preserve explicit/no-silent-fallback rules: selected `toolchain`, `tool`, env provider, and `CONAN_HOME` are explicit; absent new fields keep legacy host-PATH behavior for existing configs.
- Config schema additive optional fields only; lock schema shape unchanged; host paths/executable digests stay in `.polyorch/local-state.json`/provenance, never portable lock.
- No new dependencies; archive download/extract uses existing private cache/atomic/lock/confinement/`ArchiveLimits` rules; no shell; clean env excludes ambient credentials.
- Modes: default/locked materialize allowed where existing provider rules allow; `--frozen` never downloads/installs/invokes tools/network and verifies existing cache/toolchain/outputs; `polyorch tool install/remove` remains default-only.
- TUI remains thin/read-only for config; all new UI text sanitized; no new `#[ignore]`; existing tests are migrated stronger, never deleted.
- Test commands: bin tests `cargo test --locked -p polyorch-cli --bin polyorch <filter> -- --test-threads=1`; CLI integration `cargo test --locked -p polyorch-cli --test <name> <filter> -- --test-threads=1`; provider tests `cargo test --locked -p polyorch-providers --test <name> -- --test-threads=1`; config tests `cargo test --locked -p polyorch-config -- --test-threads=1`; never pass two positional filters; bin-only crate never `--lib`.
- Final gates: fmt/clippy/workspace tests/`check.sh --strict`/six lanes/debug binary rebuild; schema/diagnostic/doc-example/context-budget sync when docs/schemas change.

## Review Focus

1. **No silent fallback:** `toolchain = "pixi"` with missing vcpkg/conan must fail `POLYORCH_TOOL_MISSING` (or env error), never use host PATH; `tool = "system"` must never read Pixi/managed cache.
2. **Frozen purity:** a managed tool or Conan home missing under `--frozen` fails without network/writes/tool invocation; locked missing managed tool fails with install hint, no hidden download.
3. **Managed cache safety:** vcpkg bundle download path traversal/symlink/oversize/wrong digest leaves no partial install; install/remove never mutates workspace.
4. **Conan profile/home isolation:** ambient `~/.conan2` never read implicitly; generated profile digest changes are detected under locked/frozen; explicit `profile` behavior preserved.
5. **TUI truthfulness:** Dependencies/Environment Details show effective toolchain/source/tool/hint, never stale/unknown as enabled; Install/Verify actions obey disabled/running/clean semantics and stream logs/cancel via existing path.

## Acceptance and Test Coverage Matrix

| Requirement | Owning task(s) | Exact automated tests | Negative proof / gate |
|---|---|---|---|
| R1 config fields/defaults/toolchain+tool validation | 1 | `deps_toolchain_tool_fields_parse_and_validate`, `deps_toolchain_unknown_env_and_bad_tool_fields_rejected`, `deps_toolchain_defaults_and_schema_golden` | remove validation/allow unknown env -> red |
| R2 materialize env before deps + strict tool resolution + `--toolchain` override | 2 | `deps_toolchain_env_activation_reaches_provider_context`, `deps_toolchain_missing_tool_fails_closed_no_host_fallback`, `cli_toolchain_override_switches_dep_resolution` | drop env delta/fallback host -> red |
| R3 managed vcpkg bundle install/list/verify/remove + pinned catalog | 3 | `tool_vcpkg_bundle_install_verify_remove_local_archive`, `tool_vcpkg_bundle_rejects_bad_digest_and_unsafe_entries`, `builtin_catalog_vcpkg_bundle_matches_pins` | corrupt digest/symlink/missing metadata -> red |
| R4 provider init/invoke: vcpkg root/cache, Conan home/profile/digest, managed/system/toolchain sources | 4 | `vcpkg_tool_source_resolution_and_root_discovery`, `conan_home_isolation_profile_digest_and_init`, `deps_provider_locked_frozen_managed_tool_matrix` | skip root check/home isolation/frozen check -> red |
| R5 `deps install` CLI lifecycle + doctor fields + diagnostics/contracts/goldens | 5 | `deps_install_prewarms_initializes_and_emits_events`, `deps_install_locked_frozen_mode_matrix`, `doctor_reports_deps_toolchain_tool_source_and_hints` | remove managed ensure/init/frozen verify -> red |
| R6 TUI details + Dependencies actions + launch toolchain flag | 6 | `ide_deps_details_show_toolchain_source_tool_and_hint`, `ide_deps_install_verify_actions_dispatch_and_gate`, `tty_fullscreen_deps_install_action_stream_and_cancel` | drop action gate/details field -> red |
| R7 example/smoke/docs/evidence/full gates | 7 | `examples/cpp-deps` real smoke + gate chain; `tui_view` doc markers if CLI/TUI docs changed | check.sh/lanes + real smoke log |

## File Structure

- Modify: `crates/polyorch-config/src/lib.rs` — `Defaults`, `DepBinding`, validation.
- Modify: `schemas/polyorch.schema.json`, `tests/fixtures/schema/polyorch/valid/`, `invalid/`, `tests/golden/schema-freeze.json`, `tests/golden/contract-freeze.json`, docs generated files.
- Modify: `crates/polyorch-cli/src/lockfile.rs` — env selection/providers order, provider context activation, `process_dependencies`, provider status/explain/lock.
- Modify: `crates/polyorch-providers/src/dependency.rs` — provider context helpers, tool source/root/home helpers; `vcpkg.rs`, `conan.rs`.
- Modify: `crates/polyorch-cli/src/tool.rs` — catalog bundle kind, multi-artifact install/verify/list/remove.
- Modify: `crates/polyorch-cli/src/main.rs`, `run.rs` — flags `--toolchain`, command `deps`, doctor fields, `deps install`, `deps verify`/frozen path.
- Modify: `crates/polyorch-cli/src/tui_exec.rs`, `tui_action.rs`, `tui_fullscreen.rs`, `tui_fullscreen/tests.rs`, `tests/tui_exec.rs` — details/actions/stream.
- Modify: `examples/cpp-deps/` + `scripts/ci/test-deps-real.sh` — real toolchain switch example.
- Create: `docs/governance/deps-toolchain-evidence.md`; update docs derived/adapters/environment/cli/tutorials and `docs/plans/README.md` as needed.
- Tests: `crates/polyorch-config/tests/config_parser.rs`; `crates/polyorch-providers/tests/dependency_providers.rs`; `crates/polyorch-cli/tests/{t2a2_tool,t2a2_deps,d82_doctor,tui_exec}.rs`; `crates/polyorch-cli/src/tui_fullscreen/tests.rs`.

## Migration Matrix

| Existing test/fixture | Migration |
|---|---|
| `deps_vcpkg`/`deps_conan` fixtures and `t2a2_deps.rs` | Add toolchain/tool fields only in new cases; preserve legacy cases proving host-PATH compatibility. Update prefix expectations only for new binding ids. |
| `t2a2_tool.rs` `seed_installed` and catalog tests | Keep pixi/uv metadata shape; add bundle entries/fields and local bundle fixture; existing install/verify/remove assertions stay. |
| `d82_doctor.rs` deps check assertions | Existing fields unchanged; add new toolchain/source/root/home fields; update JSON golden only for additive fields. |
| `tui_fullscreen/tests.rs` `config_app`/`sample_app` Dependencies fixtures | Add toolchain/source/tool/root/home fields to richer fixture; update action count from 36 to 38 if `deps.install`/`deps.verify` added; existing action assertions migrated. |
| `docs/plans/README.md`, `docs/derived/{cli,adapters,environment}.md`, `docs/derived/onboarding.md` | Document new fields/commands/flags, environment switching, managed vcpkg lifecycle, Conan home policy. |

---

### Task 1: Config schema, parser, and validation for dependency toolchains/tools

**Files:**
- Modify: `crates/polyorch-config/src/lib.rs`, `schemas/polyorch.schema.json`
- Test: `crates/polyorch-config/tests/config_parser.rs`, schema fixtures/goldens
- Docs: `docs/derived/cli.md`, `schemas/polyorch.schema.json` generated/frozen hash

**Interfaces:**
- Produces:
  - `Defaults.toolchain: Option<String>`
  - `DepBinding.toolchain: Option<String>`, `DepBinding.tool: Option<String>`, `DepBinding.tool_version: Option<String>`, `DepBinding.conan_home: Option<String>`
  - methods `Config::resolve_dep_toolchain(&self, dep_id: &str, override_id: Option<&str>) -> Result<Option<&str>, ConfigError>` and `Config::dep_tool_source(&self, dep_id: &str) -> &'static str` (`"system"|"toolchain"|"managed"` with default rules)
- Validation: ids/paths, referenced env exists, `tool_version` iff `managed`, Conan managed rejected, `conan_home` workspace-relative, defaults.toolchain env exists.

- [ ] **Step 1: Write failing config/schema tests**
  - Add valid fixture `tests/fixtures/schema/polyorch/valid/deps-toolchain.json` and invalid `deps-toolchain-invalid.json` with cases from DESIGN §5.
  - Add parser tests `deps_toolchain_tool_fields_parse_and_validate`, `deps_toolchain_unknown_env_and_bad_tool_fields_rejected`, `deps_toolchain_defaults_and_schema_golden`.
- [ ] **Step 2: Run tests and verify failure**
  - `cargo test --locked -p polyorch-config --test config_parser deps_toolchain -- --test-threads=1`
  - `python3 scripts/ci/validate-schemas.py`
  - Expected: compile/validation failure for missing fields.
- [ ] **Step 3: Implement additive fields/validation/schema**
  - Update structs with `#[serde(default)]`; add validation order; update schema `additionalProperties:false` properties and fixtures.
  - Regenerate schema freeze golden only after schema passes: `python3 scripts/ci/check-schema-golden.py --write`.
- [ ] **Step 4: Run tests**
  - `cargo test --locked -p polyorch-config -- --test-threads=1`
  - `python3 scripts/ci/validate-schemas.py && python3 scripts/ci/check-schema-golden.py`
- [ ] **Step 5: Commit**
  - `git add crates/polyorch-config schemas tests/fixtures/schema tests/golden docs/derived/cli.md && git commit -s -m "feat(config): add dependency toolchain and tool fields"`

### Task 2: Toolchain env propagation and strict tool resolution + `--toolchain`

**Files:**
- Modify: `crates/polyorch-cli/src/lockfile.rs`, `main.rs`, `env_select.rs` (if needed), `crates/polyorch-providers/src/dependency.rs`
- Test: `crates/polyorch-cli/tests/t2a2_deps.rs`, `crates/polyorch-cli/tests/g1a_review.rs` (flag parsing)
- Docs: `docs/derived/cli.md` flags table

**Interfaces:**
- Produces:
  - `Flags.toolchain: Option<String>` parsed by `--toolchain <env-id>`; unknown id validated via config.
  - `provider_context_with_env(root, platform, mode, env_delta: &BTreeMap<String,String>) -> ProviderContext`
  - `process_dependencies(root, config, platform, mode, env_results: &[ProviderRunResult], toolchain_override: Option<&str>)`
  - Provider resolution: `system` uses host PATH; `toolchain` uses selected env result `env_delta` (PATH etc) only, no host fallback; errors include `toolchain` id in detail/help.
- Ensure `process_providers` runs before `process_dependencies` (already true) and selected env results include referenced deps toolchain envs even if not target active; `--env`/`--toolchain` override rules from DESIGN A1.

- [ ] **Step 1: Write failing tests**
  - `deps_toolchain_env_activation_reaches_provider_context`: fake pixi env with `vcpkg` script and task checks PATH/`VCPKG_INSTALLED_DIR`; selected toolchain env used; host fake vcpkg ignored.
  - `deps_toolchain_missing_tool_fails_closed_no_host_fallback`: selected env lacks vcpkg but host has one; expect `POLYORCH_TOOL_MISSING` detail includes toolchain id and no host invocation marker.
  - `cli_toolchain_override_switches_dep_resolution`: same config without deps toolchain/system vs `--toolchain pixi`; unknown id/conflict with `--env` behavior tested.
- [ ] **Step 2: Run tests and verify failure**
  - `cargo test --locked -p polyorch-cli --test t2a2_deps deps_toolchain -- --test-threads=1`
- [ ] **Step 3: Implement flag parsing, env selection/materialization ordering, provider context env injection, strict resolution**
  - Propagate toolchain env delta into `process_dependencies` provider context; add doctor mismatch warning? Keep for Task 5 doctor fields; Task 2 includes resolution only.
- [ ] **Step 4: Run tests**
  - `cargo test --locked -p polyorch-cli --test t2a2_deps -- --test-threads=1`
  - `cargo test --locked -p polyorch-providers --test dependency_providers -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test g1a_review -- --test-threads=1`
- [ ] **Step 5: Commit**
  - `git add crates/polyorch-cli crates/polyorch-providers docs/derived/cli.md && git commit -s -m "feat(deps): resolve provider tools from selected toolchain env"`

### Task 3: Managed vcpkg bundle in tool store

**Files:**
- Modify: `crates/polyorch-cli/src/tool.rs`, `crates/polyorch-cli/src/main.rs` (if output fields), `scripts/ci/pins.json` if catalog pins tracked there
- Test: `crates/polyorch-cli/src/tool.rs` unit tests, `crates/polyorch-cli/tests/t2a2_tool.rs`
- Docs: `docs/derived/environment.md`/`adapters.md` tool catalog

**Interfaces:**
- `CatalogEntry` gains bundle kind/fields (e.g. `kind: CatalogKind::SingleExecutable | VcpkgBundle`, `secondary_artifacts`/`root_files`), or `VcpkgBundleCatalogEntry` integrated into `CatalogEntry`; exact pinned `vcpkg@2026-11-30` entry with repo snapshot commit and tool SHA-256 from upstream metadata.
- `install_tool` supports bundle extraction atomically (policy/private cache/no symlink/no escape/ArchiveLimits), verifies both digests; `verify_metadata` validates both executable and root marker; `list_tools` reports bundle fields; `remove_tool` removes entire bundle.
- Existing `parse_spec` accepts `vcpkg`; catalog refusals for unknown versions/platform retain `POLYORCH_TOOL_VERSION_MISMATCH`; default-only mutation rules preserved.

- [ ] **Step 1: Write failing tests**
  - `tool_vcpkg_bundle_install_verify_remove_local_archive` (local archive fixture or test catalog bundle, verify fields).
  - `tool_vcpkg_bundle_rejects_bad_digest_and_unsafe_entries` (tampered digest, symlink/path escape/missing root).
  - `builtin_catalog_vcpkg_bundle_matches_pins` (catalog entry pinned fields valid, no `latest`).
- [ ] **Step 2: Run tests and verify failure**
  - `cargo test --locked -p polyorch-cli --bin polyorch tool_vcpkg -- --test-threads=1`
- [ ] **Step 3: Implement bundle catalog and lifecycle**
  - Pin exact URLs/digests verified from upstream primary source; update `pins.json` if used by generation tests; docs updated.
- [ ] **Step 4: Run tests**
  - `cargo test --locked -p polyorch-cli --bin polyorch tool -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test t2a2_tool -- --test-threads=1`
- [ ] **Step 5: Commit**
  - `git add crates/polyorch-cli scripts/ci/pins.json docs/derived && git commit -s -m "feat(tool): add managed vcpkg bundle lifecycle"`

### Task 4: Provider initialization/invocation: vcpkg root/cache and Conan home/profile

**Files:**
- Modify: `crates/polyorch-providers/src/{dependency,vcpkg,conan}.rs`, `crates/polyorch-cli/src/{lockfile,run}.rs`
- Test: `crates/polyorch-providers/tests/dependency_providers.rs`, `crates/polyorch-cli/tests/t2a2_deps.rs`
- Docs: `docs/derived/{adapters,environment}.md`

**Interfaces:**
- Vcpkg:
  - `VcpkgProvider` gains `tool_source`, `tool_version`, maybe tool lookup callback/context; methods resolve tool (managed cache path via shared resolver passed in provider context or env var) / root discovery.
  - `fn resolve_vcpkg_root(ctx: &RunContext, program: &Path) -> Result<PathBuf, ProviderError>`: explicit env `VCPKG_ROOT`, `.vcpkg-root` ancestor, `<prefix>/share/vcpkg`; error `POLYORCH_PROVIDER_VCPKG_ROOT_MISSING`.
  - Native env adds `VCPKG_ROOT`, `VCPKG_DOWNLOADS`, `VCPKG_DEFAULT_BINARY_CACHE`.
- Conan:
  - `ConanProvider` gains explicit `conan_home` (default `.polyorch/conan-home/<binding>`), initializes home on materialize, optional profile path; profile digest/generated profile handling per DESIGN A4; `CONAN_HOME` passed cleanly; verify frozen checks home/profile/toolchain/prefix; error `POLYORCH_PROVIDER_CONAN_HOME_INVALID`.
  - Provider interfaces extended via `RunContext` or provider struct fields; keep provider crate independent of CLI cache by passing managed tool path/catalog metadata resolver into RunContext or provider binding fields.
- Managed tool default auto-ensure: `polyorch deps install`/execution default mode resolves managed entry to cache (calls tool ensure before provider materialize); locked/frozen never download; missing tool error hint.

- [ ] **Step 1: Write failing tests**
  - `vcpkg_tool_source_resolution_and_root_discovery`: managed/system/toolchain source matrix; root via `.vcpkg-root`/env/prefix; missing root error; env cache paths.
  - `conan_home_isolation_profile_digest_and_init`: ambient HOME conan not used; workspace home created; explicit profile used; generated profile detect fake-tool invoked once only default; digest local-state/provenance; frozen missing/changed failure.
  - `deps_provider_locked_frozen_managed_tool_matrix`: default auto-ensure, locked missing tool error/hint/no download, frozen verify-only no tool/network.
- [ ] **Step 2: Run tests and verify failure**
  - targeted provider/CLI filters; expected red.
- [ ] **Step 3: Implement provider helpers and CLI wiring**
  - Keep existing fake-tool behavior; update fixtures/tests for new required env setup where appropriate; no host path in lock.
- [ ] **Step 4: Run tests**
  - `cargo test --locked -p polyorch-providers --test dependency_providers -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test t2a2_deps -- --test-threads=1`
- [ ] **Step 5: Commit**
  - `git add crates/polyorch-providers crates/polyorch-cli docs/derived && git commit -s -m "feat(deps): initialize vcpkg roots and conan homes"`

### Task 5: `polyorch deps install` lifecycle, doctor fields, diagnostics/contracts

**Files:**
- Modify: `crates/polyorch-cli/src/{main,run,lockfile}.rs`, `schemas/diagnostics.json`, `tests/golden/contract-freeze.json`, generated diagnostics/contract docs
- Test: `crates/polyorch-cli/tests/t2a2_deps.rs`, `d82_doctor.rs`, `g1a_review.rs`
- Docs: `docs/derived/cli.md`, `docs/derived/adapters.md`, `docs/derived/environment.md`, `docs/governance/diagnostics-registry.md`, `docs/governance/contract-freeze.md`

**Interfaces:**
- CLI `polyorch deps install [--locked|--frozen] [deps-id...]`; command event name `deps-install`; reuse env-install event/task/provenance/run-dir semantics; `--env`/`--toolchain` interaction rules.
- `doctor` deps check additive fields: `toolchain`, `toolchainProvider`, `toolSource`, `toolVersion`, `tool`, `toolPath` (local diagnostic), `vcpkgRoot`, `conanHome`, `toolchainMismatch` hint; `list`/`describe` effective binding metadata if needed.
- New diagnostic codes registered (`POLYORCH_CONFIG_UNKNOWN_ENV_BINDING`, `POLYORCH_PROVIDER_VCPKG_ROOT_MISSING`, `POLYORCH_PROVIDER_CONAN_HOME_INVALID`) with sample/coverage/docs updates via `scripts/ci/check-diagnostics.py --write`.

- [ ] **Step 1: Write failing tests**
  - `deps_install_prewarms_initializes_and_emits_events`: default install of deps with managed fake tool/pixi fake env/conan fake home; asserts NDJSON event ordering, task ids, init logs, no lock rewrite? 
  - `deps_install_locked_frozen_mode_matrix`: locked missing managed tool error, frozen verify-only no tool invocation/network/writes, unknown id exit 2, `--env`/`--toolchain` flags.
  - `doctor_reports_deps_toolchain_tool_source_and_hints`: system/pixi/managed/toolchain missing/root missing/conan home invalid; JSON fields/hints; TUI projection later.
- [ ] **Step 2: Run tests and verify failure**
- [ ] **Step 3: Implement `deps install`, doctor fields, diagnostics registry, contract tables/goldens/docs**
- [ ] **Step 4: Run tests and gates**
  - `cargo test --locked -p polyorch-cli --test t2a2_deps -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test d82_doctor -- --test-threads=1`
  - `python3 scripts/ci/check-diagnostics.py --write && python3 scripts/ci/check-diagnostics.py`
- [ ] **Step 5: Commit**
  - `git add ... && git commit -s -m "feat(cli): add deps install lifecycle and doctor fields"`

### Task 6: TUI Dependencies details, toolchain display, and install/verify actions

**Files:**
- Modify: `crates/polyorch-cli/src/{tui_action.rs,tui_exec.rs,tui_fullscreen.rs,tui_fullscreen/tests.rs}`, `crates/polyorch-cli/tests/tui_exec.rs`
- Test: unit/PTY tests; action count migrations
- Docs: `docs/derived/cli.md`/`docs/tutorials.md` help text if needed

**Interfaces:**
- New action IDs/defs: `deps.install` (default `polyorch deps install <id>`), `deps.verify` (frozen verify path); palette context Dependencies; action enablement: disabled when execution disabled/no selected deps/running; disabled error uses `action disabled: <reason>`; selecting Dependencies node details action bar shows `[Install]`/`[Verify]` in compact/full forms.
- Details lines from doctor fields: `toolchain: <id> (<provider>|host PATH)`, `tool source: ...`, `tool: ...`, `tool version: ...`, `vcpkg root: ...`, `conan home: ...`, `used by deps` on Environment Details; target/task `deps toolchain`.
- `Flags.toolchain` passed through TUI queries; TUI displays effective override marker; no config writes.

- [ ] **Step 1: Write failing unit/PTY tests**
  - `ide_deps_details_show_toolchain_source_tool_and_hint`
  - `ide_deps_install_verify_actions_dispatch_and_gate` (selected deps node, palette/footer/button/keyboard, disabled gate/running; action counts update)
  - `tty_fullscreen_deps_install_action_stream_and_cancel` (PTY observable streaming/log/cancel/terminal restore)
- [ ] **Step 2: Run tests and verify failure**
- [ ] **Step 3: Implement registry/exec command variant, details lines, help/action counts**
- [ ] **Step 4: Run tests**
  - `cargo test --locked -p polyorch-cli --bin polyorch ide_deps -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test tui_exec tty_fullscreen_deps -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1`
- [ ] **Step 5: Commit**
  - `git add ... && git commit -s -m "feat(tui): expose dependency toolchains and lifecycle actions"`

### Task 7: Update real example/smoke, docs, evidence, negative proofs, final gates

**Files:**
- Modify: `examples/cpp-deps/*`, `scripts/ci/test-deps-real.sh`, `docs/derived/{adapters,environment,cli,tutorials}.md`, `docs/plans/README.md`
- Create: `docs/governance/deps-toolchain-evidence.md`
- Test: `scripts/ci/test-deps-real.sh`, `cargo test --workspace --locked`, `bash scripts/check.sh --strict`, six lanes, debug rebuild

- [ ] **Step 1: Update example to demonstrate config switch (`toolchain = "system"`/`"pixi"`, managed vcpkg, Conan via Pixi env) and update smoke script**
  - Keep optional host-tool path instructions; verify default/locked/frozen where applicable.
- [ ] **Step 2: Write evidence doc with walkthrough rulings, test matrix, negative proofs, gate/lane results, real-tool versions**
- [ ] **Step 3: Run full gate chain and all negative proofs (plant -> red -> restore -> green)**
  - At minimum: strict toolchain fallback, managed tool digest/version, vcpkg root, Conan home/profile, frozen gate, TUI action enablement.
- [ ] **Step 4: Sync generated docs/decisions/context budget and commit**
  - `python3 scripts/decisions_archive.py --write-index`; `python3 scripts/context-budget-check.py --write`; `python3 scripts/agents/agents-cli.py sync` if `.agents` changed
  - `cargo build --locked -p polyorch-cli --bin polyorch`; final worktree clean.
- [ ] **Step 5: Commit**
  - `git add ... && git commit -s -m "docs(deps): add toolchain integration evidence"`

## Self-Review Notes

- Spec coverage: config/toolchain/tool source, managed vcpkg lifecycle, Conan home/profile, CLI `deps install`/`--toolchain`, TUI details/actions, example/smoke/evidence all have owning tasks.
- Open items: none in design; execution method/authorization pending before Task 1.
- Type/interface consistency: `toolchain` references env binding ids; provider context receives env delta; managed vcpkg catalog bundle path is shared by `tool` and provider resolution; no second lock schema.
