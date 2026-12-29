# Repeatable Install Lifecycle and Dependency Example Consolidation Evidence (D99)

> Local implementation evidence for
> [`docs/plans/install-lifecycle/PLAN.md`](../plans/install-lifecycle/PLAN.md) on branch
> `next` (2026-12-28, working tree on top of `4b911d3`; no push, public tag/release, or
> remote CI claim is made). D99 policy 5/5, follow-up decisions F1-F5, and the F5
> diagnostic code-name correction A were user-adjudicated one by one.

## Summary

Implemented the repeatable/overwrite install lifecycle for PolyOrch-managed CMake and
bundle installs, the shared diagnostic contract, CLI/TUI confirmation flows, D96 state
integration, and the `examples/dependencies` workspace consolidation.

### Managed install lifecycle

- New `polyorch_core::install` module owns destination classification, the workspace-private
  ownership ledger, transactional staging/swap, and crash recovery.
- Ledger location: `.polyorch/state/installs/<prefix-key>.json` (0600 files in 0700
  directories), keyed by SHA-256 of the normalized workspace-relative prefix. It records
  schemaVersion, prefix, owner (`target`/`action`), generation, canonical tree digest, and
  sorted entries (path, kind `file`/`dir`/`symlink`, SHA-256 content/target digest); no
  hidden marker file is written inside the installed tree and nothing enters the portable
  lock.
- Destination states: absent, empty, owned-unchanged, modified (owner mismatch and/or
  missing/extra/modified paths), foreign, and non-directory.
- Owned unchanged prefixes are replaced automatically: the new tree is copied/validated
  in `.polyorch/.tmp/install-new-*`, the old prefix is moved to
  `.polyorch/.tmp/install-backup-*` with a 0600 journal under
  `.polyorch/state/installs/journal/`, the new tree is swapped in, the new ledger is
  written, and backup/journal/staging are cleaned. Failures roll back the old prefix and
  old ledger; interrupted transactions are recovered on mutating startup and before each
  managed install (rollback when the prefix is absent/mismatched, commit-finalize when a
  complete new tree is present). Stale files from the previous owned install disappear
  with the transactional replacement.
- CMake install (`polyorch-adapters/src/cmake.rs`) and bundle install
  (`polyorch-cli/src/run.rs`) share the lifecycle; CMake pack, bundle staging/layout,
  SDK validation, safe-fs checks, workspace lock, and outputs/provenance remain intact.
- Process `[install]` commands and JS actions bound to `install` are explicitly outside
  the managed lifecycle: they receive `POLYORCH_INSTALL_PREFIX` only, own their
  destination, write no install ledger, and keep working with an existing destination.
- `clean` remains build-tree-only and never deletes an installed prefix; v1 has no
  uninstall/GC command and keeps `dist/install/<target>` / `--prefix` naming.
- D96 integration: `doctor_state_checks` recognizes
  `.polyorch/state/installs/` and `.polyorch/state/installs/journal/` for private
  permission/symlink checks; doctor reports clean state with an active ledger and
  `state-usage` counts the state area.

### Diagnostics, CLI, and TUI contract

- Added **`POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED`** (`ADAPTER` area, error
  severity, `T1A-6` coverage) with detail `prefix`, `reason` (`foreign`/`modified`),
  `summary`, and bounded mismatch lists/counts; help explains owned auto-replace,
  interactive confirmation, and non-interactive `--replace`/new `--prefix`.
- Retained `POLYORCH_ADAPTER_INSTALL_DEST_NONEMPTY` for non-directory/legacy CMake
  destinations and `POLYORCH_ADAPTER_BUNDLE_DEST_NONEMPTY` for non-directory/bundle-pack
  destinations; the CMake old-code summary/help was narrowed accordingly.
- Synchronized `schemas/diagnostics.json` (145 codes), generated registry/contract docs,
  samples, `tests/golden/diagnostic-coverage.json`, and `tests/golden/schema-freeze.json`
  via the repo writers; schemas v1 area enum/pattern remain unchanged.
- CLI: `--replace` is a typed flag scoped to managed installs (`main.rs`) while the
  existing `fs copy`/`fs link --replace` passthrough remains unchanged
  (`main.rs:1730`, `main.rs:1783`).
- Direct CLI preflight runs read-only inspection after the workspace lock: foreign or
  modified destinations prompt on a human TTY (stdin+stdout terminal, no `--json`, no
  `CI`; `y`/`yes` only; default No; N/Enter/EOF/Ctrl-C cancel unchanged with non-zero
  exit). Non-interactive contexts (`--json`, non-TTY, CI, TUI worker) never read stdin and
  fail closed with the shared diagnostic and `--replace` hint. `--replace` bypasses the
  prompt. Cancellation/read uses a bounded `poll` loop that also checks the SIGINT flag.
- Full-screen TUI performs a read-only shared-engine preflight before spawning its
  `--json` worker: foreign/modified install shows the existing `ConfirmKind` modal;
  cancel starts no worker/run and leaves the prefix unchanged; confirm re-enters the
  action with `Flags.replace = true` and the worker `child_args` adds `--replace` only
  for `install`; the worker revalidates at install time (race backstop). Preflight uses
  `crates/polyorch-cli/src/run.rs::preflight_install_for_target` and does not duplicate
  ledger mechanics in the UI.

### Dependency example consolidation

- `examples/cpp-deps/` moved to `examples/dependencies/` (git-tracked files preserved);
  workspace/package/Pixi environment name is `dependencies-example`, targets and CMake
  projects/executables/build directories are `vcpkg_smoke`/`conan_smoke`, one shared
  `polyorch.toml`/`polyorch.lock` and `pixi.toml`/`pixi.lock`; `vcpkg/` and `conan/`
  remain source subdirectories. **Default env/toolchain is `pixi`** (`defaults.env`,
  `defaults.toolchain`, `deps.fmt.toolchain`, `deps.zlib.toolchain`) with `[env.system]`
  retained for explicit `--env system --toolchain system` override; `polyorch.lock` was
  regenerated with the CLI (`clean` with the new manifest).
- `scripts/ci/test-deps-real.sh` accepts `vcpkg|conan|all` (default `all`), rejects
  unknown selectors with exit 2, checks only the selected provider's tools (plus shared
  PolyOrch/pixi/cmake/ninja tools), scopes `deps install` ids per provider, tests the
  default Pixi toolchain paths (locked/frozen) and then the explicit system override,
  and now runs real SDK `pack`, explicit-prefix `install` first/repeat, installed-file
  assertions, tampered-prefix `POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED` refusal,
  and `--replace` restoration for each selected provider target.
- Nightly CI escalation (PIT-69): `.github/workflows/nightly.yml` adds
  `dependencies-real-nightly`, which verifies the pinned Pixi download from
  `scripts/ci/pins.json`, materializes `examples/dependencies`'s Pixi env, builds the CLI,
  and runs `test-deps-real.sh all`. It is optional/nightly (not a hermetic PR lane) and
  was not executed from this local host (workflow validation only; no remote CI claim).
- `scripts/ci/test-examples-real.sh` selector/path/tool checks/self-test updated to
  `dependencies`; `docs/derived/cli.md`, `adapters.md`, `environment.md`,
  `examples/README.md`, `examples/dependencies/README.md`, `scripts/ci/README.md`, and
  `.gitignore` updated.
- `crates/polyorch-cli/tests/example_log_matrix.rs` and
  `tests/golden/log-contract/{dependencies.json,failures.json}` updated/regenerated;
  coverage remains 49 execution + 23 capability + 7 failure cells.
- Eleven historical plan/evidence files received the one-line English former-path note
  while preserving original commands/paths: `docs/governance/{deps-provider-evidence,
  deps-toolchain-evidence,target-actions-evidence,logging-contract-evidence}.md`,
  `docs/plans/deps-toolchain/{DESIGN,PLAN}.md`,
  `docs/plans/deps-toolchain-revision/PLAN.md`,
  `docs/plans/local-state-architecture/{DESIGN,PLAN}.md`,
  `docs/plans/target-actions/PLAN.md`, `docs/plans/logging-contract/PLAN.md`.
- `tests/golden/log-contract` and example docs now refer to `examples/dependencies`,
  `vcpkg_smoke`, `conan_smoke`; no stale live references remain except the intended
  former-path note in `examples/dependencies/README.md` and historical notes.

## Files changed (main)

- `crates/polyorch-core/src/install.rs` (new), `src/lib.rs`, `src/fs.rs`,
  `crates/polyorch-adapters/src/{lib,cmake}.rs`,
  `crates/polyorch-cli/src/{main,run,tui_exec,tui_fullscreen}.rs`,
  `crates/polyorch-cli/tests/{install_lifecycle.rs (new),tui_exec.rs,example_log_matrix.rs}`,
  `crates/polyorch-cli/src/tui_exec.rs` unit coverage, `crates/polyorch-config/tests/contract_freeze.rs`.
- `schemas/diagnostics.json`, `docs/governance/{diagnostics-registry,contract-freeze}.md`,
  `tests/fixtures/diagnostics/sample-objects.json`,
  `tests/golden/{diagnostic-coverage,schema-freeze}.json`.
- `examples/cpp-deps -> examples/dependencies` and updated example files; `scripts/ci/`
  smoke scripts/README; derived docs; historical notes; `tests/golden/log-contract/`.

## Follow-up: real action remediation (2026-12-28)

A real TUI run of `examples/dependencies` exposed that `conan_smoke#pack` failed with
`POLYORCH_ADAPTER_CMAKE_SDK_INCOMPLETE`: the example CMake projects installed only an
executable (no header, CMake package config, pkg-config `.pc`, license, or library), so
the CMake SDK completeness gate correctly rejected pack. After those rules were added,
the real Conan target progressed further and exposed `POLYORCH_ADAPTER_SDK_ABSOLUTE_PATH_LEAK`
from Conan `CMakeDeps`/`CMakeToolchain` absolute package-folder metadata copied into the
exported provider prefix.

Fixed on the example side without weakening the SDK/path-leak gates:

- Both `examples/dependencies/{vcpkg,conan}/CMakeLists.txt` now build a small library +
  smoke executable, install header/exported CMake config/relocatable `.pc`/license, and
  register a CTest smoke test; matching headers, library sources, `.pc`, and `LICENSE`
  files were added.
- `examples/dependencies/conanfile.py` now removes the `find_paths` toolchain block
  (avoiding absolute package-folder paths), omits generated `CMakePresets.json`, uses
  PolyOrch's `CMAKE_PREFIX_PATH`/`CMAKE_TOOLCHAIN_FILE`, and copies the resolved
  `zlib` `include/` and `lib/` payload into the provider output prefix for a relocatable
  exported SDK.
- Real/mostly-real local verification: the vcpkg CMake project configure/build/CTest/
  install passed using the Pixi C++ compiler and a temporary compatible `fmt` config;
  the Conan recipe was run with a temporary Conan home copied from the existing
  materialized cache, then its CMake project configure/build/CTest/install passed with
  the generated toolchain/prefix (no absolute paths in metadata), and the real
  PolyOrch build/test/run actions passed earlier with the materialized Pixi state;
  both install trees contain all SDK completeness artifacts. `polyorch.lock` was
  regenerated after the source changes. The fake-provider all-action test also guards
  the CMake/Conan source files against regressing these SDK rules.
- Remaining honest limit: full `polyorch pack` for `conan_smoke` on this host after the
  recipe change requires Conan provider re-materialization with network access
  (`center2.conan.io` currently returns SSL EOF here), and `vcpkg_smoke` real pack
  requires the vcpkg provider bundle unavailable on this host; both real pack
  invocations are recorded as environment-blocked rather than passed; the hermetic
  matrix/new `dependencies_example_all_actions_default_pixi_and_explicit_install_lifecycle`
  test passes all actions with default Pixi.

## X3 install/export follow-up and vcpkg export metadata fix (2026-12-28)

- Implemented Task X3: `examples/dependencies/polyorch.toml` now configures default
  install prefixes `dist/install/vcpkg_smoke` / `dist/install/conan_smoke` and an
  explicit `[bundles.dependencies] layout = "isolated"` bundle with both targets as
  members; `examples/dependencies/polyorch.lock` was regenerated with tooling after
  the config change.
- Fixed the real `vcpkg_smoke#pack` leak exposed in the TUI: vcpkg materializes
  local bookkeeping under the binding prefix `vcpkg/` (including
  `compiler-file-hash-cache.json` and `manifest-info.json` with workspace absolute
  paths). SDK export now skips provider-local export excludes
  (`dependency_prefix_export_excludes` -> `vcpkg/`) via
  `state_fs::copy_tree_excluding_top`; the consumer triplet payload
  (`x64-linux/...`) still exports unchanged and the SDK absolute-path leak scan
  remains fail-closed.
- Hermetic regression coverage: fake vcpkg writes absolute-path
  `vcpkg/compiler-file-hash-cache.json` and `vcpkg/manifest-info.json`; the existing
  dependencies all-action lifecycle test asserts the triplet payload is kept and
  `deps/vcpkg/fmt/vcpkg` is absent. New
  `dependencies_example_isolated_bundle_pack_install_lifecycle` covers bundle
  plan/pack/install, isolated member trees with differing licenses, repeat install,
  modified refusal/`--replace`, missing-prefix refusal, ledger state, and doctor; the
  install lifecycle suite covers default prefixes, explicit `--prefix` override,
  and locked clean; `polyorch.lock` freshness is covered by `clean <target> --locked`
  plus stale-lock negative proof N61.
- Real local verification on existing materialized Pixi/provider state:
  `pack target:vcpkg_smoke`, `pack target:conan_smoke`, default-prefix
  `install target:vcpkg_smoke`, default-prefix `install target:conan_smoke`, and
  `install bundle:dependencies --prefix dist/install/dependencies` all exited 0;
  `dist/install/dependencies/{vcpkg_smoke,conan_smoke}/` contain isolated SDK trees.
  Full `scripts/ci/test-deps-real.sh` was not executed as a single run here; its
  real-tool requirements remain environment-limited and are recorded honestly.

## Verification

| Check | Command | Result (2026-12-28) |
|---|---|---|
| Workspace tests | `cargo test --workspace --locked` | rc=0; **795 passed** across 57 test binaries, 0 failed/ignored |
| Install lifecycle suite | `cargo test -p polyorch-cli --locked --test install_lifecycle` | 8 passed (bundle/CMake/process boundary/CLI PTY/default-prefix + explicit-override plan + locked clean/fs flag; TUI behavior in `tui_exec`) |
| Core lifecycle suite | `cargo test -p polyorch-core --locked install::tests` | 5 passed (ledger, repeat/stale, foreign/modified/non-dir, recovery rollback/commit, symlink/state safety) |
| TUI overwrite PTY | `cargo test -p polyorch-cli --locked --test tui_exec tty_fullscreen_install_overwrite` | 1 passed (cancel no worker/no changes; confirm passes `--replace` and installs) |
| Example log matrix | `cargo test -p polyorch-cli --locked --test example_log_matrix` | 7 passed; all 16 cells (8 standard verbs × `vcpkg_smoke`/`conan_smoke`) with default `pixi` env; 51 execution + 21 capability + 7 failure cells; default-prefix and isolated-bundle lifecycle tests with fake providers; vcpkg metadata export exclusion guarded |
| Diagnostics/schema self-tests | `python3 scripts/ci/check-diagnostics.py --self-test && python3 scripts/ci/check-diagnostics.py`; `python3 scripts/ci/check-schema-golden.py --self-test && python3 scripts/ci/check-schema-golden.py` | rc=0; 145 codes/coverage/samples/docs fresh; 6 schemas/86 fixtures; no ad-hoc codes |
| Formatting | `cargo fmt --all -- --check` | rc=0 (check-only; touched Rust files formatted with `rustfmt --edition 2021`) |
| Clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | rc=0 (only pre-existing workspace package repository warning from Cargo) |
| Governance gates | `bash scripts/check.sh --strict` | **ok=38 skip=0 fail=0** (after evidence file added) |
| CI lanes | `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}` | `msrv`, `integration`, `security`, `system`, `perf` PASS; `fast` PASS after evidence link added |
| Smoke script syntax/selectors | `bash -n scripts/ci/test-deps-real.sh && bash -n scripts/ci/test-examples-real.sh`; `test-deps-real.sh bogus`; `test-examples-real.sh --self-test`; `test-examples-real.sh bogus` | syntax rc=0; bogus selectors exit 2; self-test PASS (missing tool `BLOCKED`, never `PASS`); workflow checker validates the new nightly job |
| Nightly real SDK smoke wiring | `python3 scripts/ci/check-ci-workflows.py --self-test && python3 scripts/ci/check-ci-workflows.py` | rc=0; `dependencies-real-nightly` uses pinned checkout/runner, pinned Pixi URL+SHA from `pins.json`, and `test-deps-real.sh all`; not run remotely from this local host |
| Historical rename notes | loop over the eleven files checking the note | all eleven present; original commands/paths preserved |
| Stale live path | `rg -n -e examples/cpp-deps -e cpp_vcpkg -e cpp_conan -e tutorial/cpp-deps` excluding historical dirs/former note | no stale live references; intended former-path note in `examples/dependencies/README.md` |
| Real provider smoke | `bash scripts/ci/test-deps-real.sh vcpkg` and `conan` | **BLOCKED/not passed**: host lacks `ninja`, `conan`, and `vcpkg` on PATH (`test-deps-real: FAIL: missing ninja on PATH`); not claimed as PASS |
| Dependency example install verify | `cargo test -p polyorch-cli --locked --test install_lifecycle dependencies_example_install`; `cargo test -p polyorch-cli --locked --test example_log_matrix dependencies_example_all_actions dependencies_example_isolated_bundle` | default env `pixi`; both targets default `install` enabled with `dist/install/<target>` prefixes; all standard actions present; no-prefix/repeat/modified/`--replace` and explicit-prefix override pass with fake providers; isolated bundle pack/install/refusal/ledger/doctor pass; real vcpkg/Conan default-prefix installs and bundle install passed manually on existing materialized state; full `test-deps-real.sh` remains environment-limited |

## Negative proofs N50-N62 (planted defect -> red -> restore -> green)

All plants were applied only to the working source, observed red with the listed command,
restored from an untouched backup, and re-verified green by the full suite above.

| ID | Planted defect | Red command (observed) | Red result | Green after restore |
|---|---|---|---|---|
| N50 | Ignore ledger ownership/missing/modified check in destination classification | `cargo test -p polyorch-core --locked install::tests::foreign_and_modified_require_replace_and_non_directory_is_distinct` | rc=101 | rc=0 |
| N51 | Allow managed replace of foreign/modified prefix when `--replace` is absent | same core test | rc=101 | rc=0 |
| N52 | Make CLI preflight treat `--json` as interactive and read/hang on stdin | `cargo test -p polyorch-cli --locked --test install_lifecycle noninteractive_foreign_destination_never_reads_stdin` | rc=101 (test timeout 10 s while stdin held open) | rc=0 |
| N53 | Rollback/recovery removes backup instead of restoring old prefix | `cargo test -p polyorch-core --locked install::tests::recovery_restores_old_prefix_and_finishes_commit_window` | rc=101 | rc=0 |
| N54 | Omit extra-path detection from ownership comparison | `cargo test -p polyorch-core --locked install::tests::foreign_and_modified_require_replace_and_non_directory_is_distinct` | rc=101 | rc=0 |
| N55 | Make `clean` delete the installed prefix when `--prefix` is supplied | `cargo test -p polyorch-cli --locked --test install_lifecycle tutorial_cpp_default_install_repeats_and_clean_preserves_prefix` | rc=101 | rc=0 |
| N56 | Route process adapter installs through managed preflight | `cargo test -p polyorch-cli --locked --test install_lifecycle process_and_js_custom_install_stay_outside_managed_lifecycle` | rc=101 | rc=0 |
| N57 | Skip symlink confinement in destination inspection | `cargo test -p polyorch-core --locked install::tests::ledger_rejects_unsafe_path_and_symlink_prefix` | rc=101 | rc=0 |
| N58 | Emit legacy `POLYORCH_ADAPTER_INSTALL_DEST_NONEMPTY` for replace-required states | `cargo test -p polyorch-cli --locked --test install_lifecycle cmake_install_repeat_modified_replace_non_directory_and_clean` | rc=101 | rc=0 |
| N59 | Drop the `--replace` passthrough to `fs copy`/`fs link` parsing | `cargo test -p polyorch-cli --locked --test install_lifecycle fs_copy_and_link_replace_flag_remains_supported` | rc=101 | rc=0 |
| N60 | Omit `--replace` from the TUI worker's `install` child args | `cargo test -p polyorch-cli --locked --bin polyorch child_args_install_replace_is_scoped_to_install` | rc=101 | rc=0 |
| N61 | Replace committed `examples/dependencies/polyorch.lock` `inputDigests.config` with zeros | `cargo test -p polyorch-cli --locked --test install_lifecycle dependencies_example_install` | rc=101 (`POLYORCH_LOCK_INPUT_DIGEST_MISMATCH`) | rc=0 |
| N62 | Change `[bundles.dependencies]` layout from `isolated` to `merged` | `cargo test -p polyorch-cli --locked --test example_log_matrix dependencies_example_isolated_bundle` | rc=101 (example config guard; merged would collide differing licenses) | rc=0 |

## Honest limits and deferred items

- **Real dependency-provider smoke is blocked** on this host (missing `ninja`, `conan`,
  and `vcpkg` on PATH); both `test-deps-real.sh vcpkg` and `conan` exited with
  `FAIL: missing ninja on PATH` and are recorded as not passed. No network/vcpkg/Conan
  materialization was attempted.
- **`vcpkg_smoke`/`conan_smoke` install lifecycle:** default `pixi`
  env/toolchain, default `dist/install/<target>` prefixes, explicit `--prefix` override,
  and locked clean checks are verified by
  `dependencies_example_install_default_prefix_and_explicit_prefix_plans`; all standard
  actions (16 cells), no-prefix/repeat/modified/`--replace`, and the isolated
  `bundle:dependencies` lifecycle are verified with hermetic fake providers; real
  default-prefix installs and bundle install passed manually on the existing
  materialized provider state. Full `scripts/ci/test-deps-real.sh` (fresh temp state,
  locked/frozen/system override) was not executed as one run here due environment/tool
  limits.
- Process `[install]` commands and JS actions bound to install remain outside managed
  transactional scope by ruling (prefix env only); future explicit uninstall/GC using the
  ownership ledger is deferred; `clean` stays build-only; `dist/install/<target>` naming
  unchanged.
- `pixi.lock` was verified to contain no former workspace/package name references; no
  Pixi lock rewrite was needed because the environment key remains `default`. Regenerating
  it with Pixi was not required.
- Moved example had no pre-existing ignored `.polyorch`/`.pixi` state at rename time; state
  created while regenerating `polyorch.lock` was removed. Pre-existing ignored state under
  `examples/tutorial/` (including the legacy `dist/install/cpp` tree from earlier local
  runs) was left untouched; under the new lifecycle such an unowned legacy prefix is
  treated as foreign and requires interactive confirmation or `--replace`.
- No commits/push/tag/release were made; all changes are local on branch `next` in the
  working tree.
