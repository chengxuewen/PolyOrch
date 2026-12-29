# Dependency Toolchain and Provider Tooling Evidence (D94)

> Note: `examples/cpp-deps` was later renamed to `examples/dependencies/`; commands below preserve the original path.

> Local implementation evidence for `docs/plans/deps-toolchain/PLAN.md` on branch
> `next` (2026-12-25). No remote push, public tag/release, or remote CI claim is made.

## Scope and rulings

- D94 / DESIGN A1-A4: explicit `[defaults].toolchain`, `[deps.<id>].toolchain`/`tool`/
  `tool_version`/`conan_home`, `--toolchain <env-id>` override, strict provider tool
  resolution (`system` host PATH, `toolchain` selected env PATH, `managed` pinned private
  bundle), managed vcpkg bundle, vcpkg root/cache mapping, workspace-local Conan
  home/profile lifecycle, and `polyorch deps install`.
- CLI/TUI walkthrough ruling A/A/A: TUI remains read-only for config edits and switches
  via config or launch flags (`--env`/`--toolchain`); TUI exposes only
  `deps.install`/`deps.verify` lifecycle actions; global `polyorch tool install/remove/
  list/verify` stays on CLI.
- Generated Conan profile ruling: default materialization runs
  `conan profile detect --force` into the workspace-local home once when `profile` is
  omitted, records the digest in `.polyorch/local-state.json` (`conanProfiles`), reuses it
  while unchanged, refuses missing/changed profiles under `--locked`/`--frozen`, and
  verifies frozen state without invoking Conan.

## Landed commits

- `be34e87` `feat(config): add dependency toolchain and tool fields`
- `7c6a1ca` `feat(deps): resolve provider tools from selected toolchain env`
- `1b86d63` `feat(tool): add managed vcpkg bundle lifecycle`
- `dfbfc32` `feat(deps): initialize vcpkg roots and conan homes`
- `c602c49` `feat(cli): add deps install lifecycle and doctor fields`
- `3811f82` `feat(tui): expose dependency toolchains and lifecycle actions`
- Task 7: example/pins/archive PAX-header support/docs/evidence (this change).

## Implementation summary

- Config/schema: additive optional fields only; unknown env refs, invalid tool values,
  managed version rules, Conan managed rejection, and workspace-relative `conan_home`
  validation; lock schema shape unchanged; config schema/golden fixtures updated
  (`6` schemas, `86` fixtures, `7` JSON files, `126` diagnostics).
- Toolchain env propagation: `--toolchain` parsed/validated (`POLYORCH_CONFIG_UNKNOWN_ENV_BINDING`),
  active env set includes referenced dependency toolchain envs, selected env delta
  reaches provider context, strict `system`/`toolchain`/`managed` resolution, and missing
  tool errors carry the toolchain id in detail/help without host fallback.
- Managed vcpkg bundle: built-in pinned `vcpkg@2026-11-30` catalog entry (repo snapshot
  commit `4a8137c3f270e790e83bf168ca4e7ddd3833e27e`, archive SHA-256
  `94c9cb0a8c20ba1b94525b0115654e6e242b14a5f50e264f747772f9b4f2fe24`; official
  `vcpkg-glibc` tool URL SHA-256
  `3a5511d35669995261b4e9befe2a947d0f30633b5cd7f316cdbe27d21aff7d81`, tool version
  `2026-11-30-43a535d19973ad34883828ded8ccac274e6905ed`); atomic private-cache
  install/verify/remove with root marker + archive/tool/snapshot tree digests (ports/scripts/triplets/versions/.vcpkg-root); core archive
  extractor safely ignores PAX global metadata headers (real upstream snapshot contains one).
- Provider init/invoke: vcpkg resolves `VCPKG_ROOT` from explicit env, executable
  ancestor `.vcpkg-root`, or `<env-prefix>/share/vcpkg`; missing root fails
  `POLYORCH_PROVIDER_VCPKG_ROOT_MISSING`; downloads/binary cache map to
  `.polyorch/cache/vcpkg/<binding-id>/` unless env supplies them; managed tool source
  always uses the pinned bundle root (ignoring ambient `VCPKG_ROOT`). Conan always uses
  `.polyorch/conan-home/<binding-id>` (or workspace-relative `conan_home`), never reads
  ambient `~/.conan2` or an ambient `CONAN_HOME`, rejects symlinked homes, passes
  `CONAN_HOME` cleanly, and records/verifies generated profile digests in local-state.
  Dependency tool identity (`depsTools`) is recorded in local-state and dependency
  provenance task records.
- CLI: `polyorch deps install [--locked|--frozen] [deps-id...]` emits `deps-install`
  NDJSON/provenance with env and deps task ids, composes `--env`/`--toolchain`, rejects
  `--dry-run` before any write, and auto-ensures managed vcpkg only in default mode. Doctor adds deps
  `toolchain`/`toolchainProvider`/`toolchainOverride`/`toolSource`/`toolVersion`/`tool`/
  `toolPath`/`vcpkgRoot`/`conanHome` and hints; env checks add `usedByDeps`.
- TUI: Dependencies Details show toolchain/source/tool/version/root/home/hint; Environment
  Details show `used by deps`; target/task Details show `deps toolchain`; Dependencies
  action bar/palette/footer/keyboard expose `[Install i]` (`deps.install`) and
  `[Verify v]` (`deps.verify`) through the existing gate/stream/cancel/log path;
  `--toolchain` is forwarded to child queries/actions; action registry count is 38.
- Example/smoke: `examples/cpp-deps` defaults to `toolchain = "system"` with managed
  vcpkg `fmt` and host Conan `zlib`, and declares a committed `pixi.toml`/`pixi.lock`
  toolchain env (CMake/Ninja/compilers/Conan/git/coreutils) for `--env pixi --toolchain
  pixi`; `scripts/ci/test-deps-real.sh` covers managed vcpkg, system and Pixi toolchains,
  locked/frozen, `deps install`, and doctor fields.

## Test matrix

| Area | Command / test | Result |
|---|---|---|
| Config/schema | `cargo test --locked -p polyorch-config -- --test-threads=1` | 18 parser + 3 contract-freeze passed |
| Toolchain propagation | `cargo test --locked -p polyorch-cli --test t2a2_deps -- --test-threads=1` | 11 passed (includes strict missing-tool/no-fallback, override, deps install, managed matrix) |
| Provider lifecycle | `cargo test --locked -p polyorch-providers --test dependency_providers -- --test-threads=1` | 11 passed (vcpkg root/source matrix, Conan home/profile, mutation, frozen) |
| Tool store | `cargo test --locked -p polyorch-cli --bin polyorch tool -- --test-threads=1`; `--test t2a2_tool` | 8 + 2 passed (bundle local install/verify/remove, unsafe entries, pins) |
| Doctor | `cargo test --locked -p polyorch-cli --test d82_doctor -- --test-threads=1` | 11 passed (toolchain/source/tool/root/home/hints) |
| TUI details/actions | `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen -- --test-threads=1` | 165 passed |
| TUI PTY | `cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1` | 70 passed (stream/cancel/terminal restore incl. live provider log tests) |
| Schema contract | doctor envelope validated against `schemas/query.schema.json` in `d82_doctor` | PASS (query golden refreshed) |
| Workspace | `cargo test --workspace --locked` | rc=0; 50 groups, 622 passed, 0 failed/ignored |
| Lint | `cargo clippy --workspace --all-targets --locked -- -D warnings` | PASS |
| Governance gates | `bash scripts/check.sh --strict` | 38/38 PASS on clean tree (local generated ignored `examples/*/.polyorch` artifacts trigger gate-i18n C4 and yield 37/38 until moved aside) |
| CI lanes | `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}` | all six PASS locally (2026-12-25) |
| Real-tool smoke | `scripts/ci/test-deps-real.sh` (vcpkg `2026-11-30-43a535...`, Conan `2.32.0`, Pixi env cmake 4.5.1/ninja 1.13.2/gcc 15.3.0) | PASS (system + Pixi toolchains, managed vcpkg, locked/frozen, deps install, doctor) |

## Negative proofs (plant -> red -> restore -> green)

All plants were applied to committed implementation files, the targeted test was observed
red, the file restored from backup, and the same test observed green.

| Negative proof | Plant | Red test | Result |
|---|---|---|---|
| Strict toolchain no host fallback | Append host PATH to `ToolSource::Toolchain` lookup | `deps_toolchain_missing_tool_fails_closed_no_host_fallback` | RED then GREEN restored |
| Managed tool digest | Disable executable digest mismatch check in `verify_metadata` | `tool_vcpkg_bundle_install_verify_remove_local_archive` | RED then GREEN restored |
| vcpkg root derivation | Return workspace root instead of `POLYORCH_PROVIDER_VCPKG_ROOT_MISSING` | `vcpkg_tool_source_resolution_and_root_discovery` | RED then GREEN restored |
| Conan home isolation | Default Conan home to ambient `$HOME/.conan2` | `conan_home_isolation_profile_digest_and_init` | RED then GREEN restored |
| Frozen profile gate | Skip generated profile validation in frozen verify | `conan_home_isolation_profile_digest_and_init` | RED then GREEN restored |
| TUI action enablement | Ignore `running` in `deps.install`/`deps.verify` gate | `ide_deps_install_verify_actions_dispatch_and_gate` | RED then GREEN restored |

## Real-tool versions and evidence notes

- Managed vcpkg repo snapshot commit `4a8137c3f270e790e83bf168ca4e7ddd3833e27e`;
  `vcpkg version`: `2026-11-30-43a535d19973ad34883828ded8ccac274e6905ed`.
- Conan `2.32.0`; Pixi env from `examples/cpp-deps/pixi.lock` (cmake 4.5.1, ninja 1.13.2,
  gcc 15.3.0, git 2.56.1, coreutils 9.13).
- Real smoke was run with a local mirror of the pinned vcpkg archive/tool assets and
  workspace-local Conan home; no ambient `~/.conan2` state was used by the providers.
- Local ignored build state under `examples/*/.polyorch` can trigger the C4 gate-i18n
  scan; moving those generated directories aside yields 38/38 clean-tree gates.
- Deferred platform runners and real remote CI evidence remain out of scope (Linux x64
  local slice only); TUI remains read-only for config edits by ruling.

## Fresh-context review disposition

A fresh-context read-only whole-branch review of `dbecfbb..HEAD` was run after Task 7.
All Blocking/Important findings were addressed before final verification:

- **Blocking:** added doctor check fields (`toolchain`, `toolchainProvider`,
  `toolchainOverride`, `toolSource`, `toolVersion`, `toolPath`, `vcpkgRoot`,
  `conanHome`, `usedByDeps`) to `schemas/query.schema.json`, refreshed schema golden, and
  added an envelope validation assertion in `d82_doctor`.
- **Important:** Conan `verify_locked` now resolves the tool path (stat-only) so frozen
  verification fails `POLYORCH_TOOL_MISSING` when the selected env lacks `conan`; vcpkg
  bundle metadata now stores/verifies `rootDigest` over the immutable snapshot paths plus
  identity fields; managed vcpkg ignores ambient `VCPKG_ROOT` and Conan ignores ambient
  `CONAN_HOME`/`~/.conan2`; `deps install --dry-run` exits 2 before writes.
- **Minors fixed:** `(override)` only when `--toolchain` differs from effective config;
  frozen Conan rejects symlinked homes; `tool = "toolchain"` requires a declared
  toolchain/default at config validation and `resolve_dep_tool_source` returns config
  errors; local-state `depsTools` + provenance `toolchains` records added; docs drift
  corrected (architecture/modules/cli/adapters/example/evidence).
- **Post-review follow-up (approved option B):** provider materialization was moved into
  the run event phase and implemented as live structured provider tasks: a thread-safe
  `EventSink`, `ProviderLogSink` on `RunContext`, line-streamed native command execution
  (`output_streamed_with_retry`), and shared `ProviderTaskStream` emission for
  build/test/run and `deps install`; added live PTY streaming/cancel tests and a provider
  log task regression test.
- **Deferred:** none open from this review; platform runner/remote CI evidence remains
  deferred as recorded in the plan. Final gates were rerun after these fixes (see status
  table and lane logs).


## D95 Dependency State Isolation and TUI Session Switching (2026-12-25)

D95 plan/spec: `docs/plans/deps-toolchain-revision/DESIGN.md` and `PLAN.md`.
Adjudicated 6/6 one by one on 2026-12-25; implemented locally on branch `next`.
D94 remains active except for dependency state layout/fingerprints, materialization
scope, and TUI session switching which D95 supersedes.

### Landed commits

- `33ce263` `docs(deps): finalize D95 revision plan`
- `5d4adba` `feat(deps): isolate dependency state by toolchain`
- `4fe48a2` `fix(deps): scope materialization and protect locked rebuilds`
- `c8ab360` `feat(tui): switch session env and toolchain`
- Final D95 docs/evidence/smoke/review fix commit (this change).

### Implementation summary

- Dependency state is scoped by `binding-id + toolchain-id` under
  `.polyorch/deps/<provider>/<binding>/<toolchain>`,
  `.polyorch/conan-home/<binding>/<toolchain>`, and
  `.polyorch/cache/vcpkg/<binding>/<toolchain>` (explicit `conan_home` is a base
  resolving to `<conan_home>/<toolchain>`). Local-state `dependencyStates`,
  `depsTools`, and `conanProfiles` use `(provider, id, toolchain)` composite keys;
  legacy records without toolchain are preserved but ignored for verification.
- vcpkg receives explicit `--x-buildtrees-root`/`--x-packages-root` in workspace
  cache; managed tool root remains untouched. Conan generated profile records
  include toolchain context; fingerprint/mismatch detection rejects stale state
  under frozen.
- Execution materializes only active-plan deps and their toolchain envs;
  `deps install` without ids prewarms all, explicit ids scope deps and envs.
  Locked/default materialization backs up existing prefix/home/local-state and
  restores it on failure (provider-generated absolute paths prevent relocated
  staging; backup/restore preserves final paths and old state).
- TUI session `env.activate` (`a`) links `--env` + `--toolchain`; selecting both
  startup defaults clears the override; `env.reset` (`d`) appears/enables only
  with an active override; refresh/describe/child args use effective flags;
  no config writes; running disables actions.
- Docs/example/smoke updated for toolchain-scoped paths, scoped execution,
  cleanup guidance, TUI session switching, and `binutils` added to the cpp-deps
  Pixi environment/lock so a fresh isolated Pixi vcpkg build finds `ar`.

### D95 test matrix

| Area | Command / test | Result |
|---|---|---|
| Provider state isolation | `cargo test --locked -p polyorch-providers --test dependency_providers -- --test-threads=1` | 13 passed (toolchain-scoped paths, vcpkg scratch redirect, Conan explicit home/profile, composite local-state/fingerprint/tool identity) |
| CLI deps contracts | `cargo test --locked -p polyorch-cli --test t2a2_deps -- --test-threads=1` | 23 passed (scoped execution, frozen-scoped ignore, unreferenced invalid manifest skip, shared binding once/no needs env, deps subset, symlink home backup gate, backup failure preservation, env activation fingerprint, locked restore/tamper) |
| Doctor/TUI units | `cargo test --locked -p polyorch-cli --bin polyorch -- --test-threads=1` | 251 passed (env session activation/reset, effective flags, details/action registry=40) |
| TUI PTY | `cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1` | 71 passed (env activate/reset session PTY, live logs/stream/cancel/terminal restore) |
| Workspace | `cargo test --workspace --locked` | rc=0; 50 groups, 637 passed, 0 failed/ignored |
| Lint | `cargo clippy --workspace --all-targets --locked -- -D warnings` | PASS |
| Governance gates | `bash scripts/check.sh --strict` | 38/38 PASS clean tree (move ignored example `.polyorch` aside then restore) |
| CI lanes | `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}` | all six PASS locally (2026-12-25; rerun for D95) |
| Real-tool smoke | `scripts/ci/test-deps-real.sh` with local tool mirror/download caches | PASS (system + pixi isolated builds, locked/frozen, deps install, doctor) |

### D95 negative proofs (plant -> red -> restore -> green)

| Negative proof | Plant | Red test | Result |
|---|---|---|---|
| Toolchain path isolation | Drop `<toolchain-id>` from dependency prefix helper | `dependency_state_is_toolchain_scoped_and_vcpkg_scratch_stays_in_workspace` | red rc 101, restored green |
| Fingerprint mismatch gate | Make dependency state match always return true | `locked_rebuilds_tampered_fingerprint_but_frozen_rejects_it` | red rc 101, restored green |
| vcpkg scratch redirect | Remove `--x-buildtrees-root`/`--x-packages-root` args | `dependency_state_is_toolchain_scoped_and_vcpkg_scratch_stays_in_workspace` | red rc 101, restored green |
| Scoped execution loop | Iterate all `config.deps.keys()` in provider phase | `execution_materializes_only_plan_referenced_deps_and_toolchain_envs` | red rc 101, restored green |
| TUI linked toolchain switch | Effective flags sets env only, not toolchain | `ide_env_actions_link_session_override_and_reset` | red rc 101, restored green |
| Frozen no-tool/no-mutation gate | Allow frozen dep materialize and drop vcpkg frozen guard | `vcpkg_dependency_provider_end_to_end_and_lock_contract` | red rc 101, restored green |

### D95 review disposition (fresh-context read-only review, 2026-12-25)

Verdict: no Blocking; 5 Important, 2 Minor. All Blocking/Important were fixed in the
review-fix commit with regression tests; minors deferred.

- **Important fixed — unreferenced deps probed:** `expected_lock` /
  `validate_providers_readonly` now filter dependency probes to active plan deps (and
  `deps install` subset/empty set for `env install`); added
  `unreferenced_dependency_manifest_is_not_probed`.
- **Important fixed — fingerprint coverage:** provider tool identity now includes
  resolved executable path + SHA-256 digest (managed and host/toolchain), and env
  fingerprint includes `.polyorch/env-activation` contents digest; added tool-replacement
  and `toolchain_env_activation_digest_invalidates_frozen_deps` tests.
- **Important fixed — Conan symlink home bypass:** `DependencyStateBackup::prepare`
  rejects symlinked Conan homes before moving anything; added
  `default_deps_rejects_symlinked_conan_home_before_backup`.
- **Important fixed — backup failure data loss:** prepare rollback only restores
  already-moved entries and no longer calls full restore on partial failure; added
  `backup_prepare_failure_preserves_existing_prefix`.
- **Important fixed — missing scope/TUI tests:** added shared-binding-once +
  needs-no-env-propagation test, TUI child args with effective `--env`/`--toolchain`,
  running-action disablement assertions, refreshed `pixi [active]` marker, and
  config/lock unchanged assertions in the PTY test.
- **Minor deferred:** rollback excludes vcpkg cache/scratch state (installed prefix/home/
  local-state preserved; cache is regenerable); stale-state diagnostics reuse existing
  verify codes without a distinct fingerprint/toolchain-change cause message.
- **Declined-to-judge ruling:** Conan generated-profile missing/changed under `--locked`
  still fails (requires explicit profile or default materialization), preserving D94's
  documented explicit-profile contract; changing toolchain under locked without explicit
  profile fails until default runs. Cost if wrong: one extra default invocation.
