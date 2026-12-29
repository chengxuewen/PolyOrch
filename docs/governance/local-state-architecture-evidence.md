# Local State Architecture Hardening Evidence (D96)

> Implementation commits: `18346c4 feat(state): harden local state reuse and recovery`,
> `d100270 fix(state): tighten env reuse and doctor read confinement`,
> `a71daf7 fix(state): enforce marker, recovery, and read invariants`,
> `03ca31e test(state): cover moved workspace and doctor schema checks`, and
> `9bc88eb chore(state): format d96 env test assertion` (2026-12-25, branch `next`).
> Docs/evidence commit follows them. No push, tag, release, or remote CI claim was
> made. Evidence is local host verification.

## Delivered surface

- **Single local-state owner:** `polyorch-core::local_state::{load,update}` owns
  `.polyorch/local-state.json` schema defaults, object validation, unknown-field
  preservation, legacy record survival, and confined atomic 0600 writes. Existing
  dependency/plugin/deps-tool writers route through it; record shapes and paths are
  unchanged.
- **Provider state roots and markers:** `polyorch-providers::state_roots` adds
  `StateRootRole`, `StateRootSpec`, `StateRootKey`, `StateEntryMarker`, and
  `required_outputs_present`. `DependencyProvider` and `EnvironmentProvider` expose
  local paths (`state_roots`) and required outputs without changing vcpkg/Conan/Pixi/
  Conda paths. Markers live under `.polyorch/state/deps/<provider>/<binding>/<toolchain>.json`
  and `.polyorch/state/env/<provider>/<binding>.json`.
- **Reuse and frozen completeness:** default/locked runs reuse state when the marker
  key/layout/fingerprint/required outputs and provider verification are valid,
  skipping native materialization while keeping provider task events. Frozen runs
  verify markers, required outputs, fingerprints, and provider outputs read-only with
  cause details (`missing-marker`, `fingerprint-mismatch`,
  `required-output-mismatch`, `missing-required-output`). Required output directories
  must be non-empty so a recreated empty prefix cannot satisfy frozen verification.
- **Rebuild transactions and crash recovery:** default/locked rebuilds write a
  `.polyorch/.tmp/tx-*.json` journal before moving Prefix/Home roots into a private
  backup directory. Failures restore old roots/local-state/marker and surface restore
  errors; mutating startup runs `recover_pending_transactions` under the workspace
  lock, restores interrupted transactions idempotently, and reaps orphan `.tmp`
  entries. Conan omitted-profile locked rebuilds validate the generated profile before
  backup and preserve `profiles/default` across the backup move; missing/changed
  profile still fails explicitly.
- **Activation fingerprint scope:** dependency env fingerprints use only the selected
  env result's activation record digest. Activation cache keys include workspace root
  and platform; writes prune stale same-identity records and dot temp files; reads are
  bounded to 1 MiB, ignore temp names, and validate no-symlink/0600/owner. Unrelated
  activation entries no longer invalidate frozen dependencies.
- **Trust boundary and legacy handling:** PolyOrch-owned state paths use fd-relative
  no-follow confinement (`polyorch-core::state_fs`) with private 0700 dirs and 0600
  files; symlinks/unsafe leaves fail `POLYORCH_LOCAL_STATE_UNSAFE_PATH` before touching
  outside targets. `WorkspaceLock`, run dirs, activation cache, local-state, markers,
  and backup/restore paths are confined; legitimate symlinks inside provider payloads
  remain allowed. Existing live state without a valid marker is refused untouched in
  default/locked/frozen with `POLYORCH_LOCAL_STATE_UNRECOGNIZED`; legacy siblings next
  to a new toolchain child do not block creating the new child; no automatic deletion
  or marker adoption is added. Doctor reports legacy/unknown paths and sizes.
- **System-toolchain cache isolation:** the system provider no longer exports
  `VCPKG_DOWNLOADS`/`VCPKG_DEFAULT_BINARY_CACHE`; vcpkg always defaults system-toolchain
  downloads/binary cache to `.polyorch/cache/vcpkg/<binding>/<toolchain>/` and drops
  vcpkg cache-redirect variables for system tool source while retaining host tool
  discovery (`PATH`, `VCPKG_ROOT`, `CARGO_HOME`, `RUSTUP_HOME`).
- **Install lifecycle ledger follow-up (D99, 2026-12-28):** managed CMake/bundle
  installs add workspace-private ownership ledgers and journals under
  `.polyorch/state/installs/` (0600 files, private 0700 directories, fd-relative
  confinement with no-follow checks and journaled prefix replacement); `doctor`
  `state-*` checks include the install directories; evidence in
  [`install-lifecycle-evidence.md`](./install-lifecycle-evidence.md) (planned/added by
  the install-lifecycle implementation).
- **Observability and hygiene:** read-only, lock-free `doctor` adds `state-usage`,
  `state-legacy`, `state-tmp-orphans`, `state-permissions`, `state-symlinks`,
  `state-activation`, `state-local`, and `runs-usage` checks (never creates/mutates
  state). `polyorch init` writes `/.polyorch/\n` to `.gitignore` only when absent.
  `gate-i18n.sh` skips generated `.polyorch` content and self-tests that planted CJK
  outside `.polyorch` still fails; `run_id` rejects `.`/leading/trailing-dot names.
- **Diagnostics/schema:** added `POLYORCH_LOCAL_STATE_UNSAFE_PATH` and
  `POLYORCH_LOCAL_STATE_UNRECOGNIZED` (128 codes), extended the `LOCAL` registry area,
  and allowed structured doctor `detail` values additively in `query.schema.json`;
  schema/diagnostics goldens regenerated.

## Test and gate matrix

| Check | Command | Result |
|---|---|---|
| Workspace tests | `cargo test --workspace --locked` | rc=0; 656 passed, 0 failed/ignored (includes 12 D96 integration tests plus core/provider unit tests) |
| Clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | rc=0 |
| Governance gates | `bash scripts/check.sh --strict` | ok=38 fail=0 with ignored `examples/*/.polyorch` present (re-run after docs update) |
| CI lane fast | `bash scripts/ci/run-lane.sh fast` | PASS on final tree |
| CI lane msrv | `bash scripts/ci/run-lane.sh msrv` | PASS |
| CI lane integration | `bash scripts/ci/run-lane.sh integration` | PASS |
| CI lane security | `bash scripts/ci/run-lane.sh security` | PASS |
| CI lane system | `bash scripts/ci/run-lane.sh system` | PASS (includes pinned clean-container bootstrap smoke) |
| CI lane perf | `bash scripts/ci/run-lane.sh perf` | PASS (same-context threshold; mismatched contexts advisory) |
| Real dual-provider smoke | `CONAN_BIN=<example pixi conan> bash scripts/ci/test-deps-real.sh` | **Blocked by external network**: fresh-workspace vcpkg reached `x-download patchelf-0.19.2-x86_64.tar.gz` from GitHub and hung; killed after ~15 minutes. Not counted as passed. `test-deps-real.sh` now starts from a fresh local-state copy (removes copied `.polyorch`/`.pixi`). |

## Negative proof matrix (observed red, restored green)

All plants were temporary edits to the implementation or gate, followed by the
targeted test, then restoration and green re-run.

| # | Planted defect | Observed red | Restored green |
|---|---|---|---|
| N1 | `check_no_symlink` treated a symlink component as acceptable | `cargo test -p polyorch-core state_fs::tests::symlink...` failed (expected `POLYORCH_LOCAL_STATE_UNSAFE_PATH`) | passed; outside target unchanged |
| N2 | `required_outputs_present` forced to accept incomplete outputs | `d96_reuse_skips_materialization_and_frozen_rejects_partial` failed (empty prefix accepted under frozen) | passed |
| N3 | Marker reuse fast path disabled (`complete = false`) | same test failed: locked reuse invoked vcpkg again | passed (zero native invocation) |
| N4 | `recover_pending_transactions` returned early without restore | `d96_journal_recovery_restores_interrupted_rebuild_and_reaps_orphans` failed (stale markerless state refused after crash) | passed; roots/local-state/marker restored, orphans reaped |
| N5 | Env fingerprint mixed directory activation listing with selected record digest | `d96_activation_scope_prunes_and_rejects_oversize` failed (unrelated activation entry invalidated frozen) | passed |
| N6 | Legacy ownership guard disabled before backup/rebuild | `d96_legacy_siblings_and_collisions_are_preserved` failed (markerless leaf rebuilt instead of `POLYORCH_LOCAL_STATE_UNRECOGNIZED`) | passed; bytes preserved |
| N7 | System provider exported ambient `VCPKG_DOWNLOADS`/`VCPKG_DEFAULT_BINARY_CACHE` | `d96_system_toolchain_ignores_host_vcpkg_cache_vars` failed (host cache path observed) | passed; workspace cache paths used |
| N8 | `local_state::update` discarded existing object/unknown fields | `polyorch-core local_state::tests::invalid...` failed (unknown nested field/legacy record lost) | passed |
| N9 | Removed `.polyorch` from `gate-i18n.sh` skip set | `bash scripts/gate-i18n.sh` failed on ignored `examples/tutorial/.polyorch` upstream CJK file | self-test and strict gate passed with `.polyorch` skipped; outside planted CJK still fails |

## Fresh-context review disposition

A fresh-context read-only review ran against the D96 design/plan and implementation
commit `18346c4`/`d100270`; all findings were fixed and covered by tests before final
gates:

| Review finding | Disposition |
|---|---|
| Blocking 1: forged/stale marker bypassed legacy guard (`marker_owned` ignored roots/outputs) | Fixed in `a71daf7`: ownership requires key + exact roots + required-output layout (`marker_layout_matches`); forged-marker test added (`d96_forged_marker_does_not_bless_legacy_state`). |
| Blocking 2: commit-window crash deadlocked recovery and rolled back committed state | Fixed in `a71daf7`: journal phase `awaiting-commit` + marker/required-output check accepts committed state, missing backups heal, old marker cleared during rebuild, commit removes journal before backup. Commit-window/missing-backup test added. |
| Important 3: weak required outputs accepted partial vcpkg/Conan state | Fixed in `a71daf7`: vcpkg requires non-empty `<prefix>/vcpkg/status` plus non-empty triplet dir; Conan requires non-empty `conan_toolchain.cmake`; regular files must be non-empty; tests updated and stray-file frozen test added. |
| Important 4: Pixi frozen accepted missing activation cache | Fixed in `a71daf7`: Pixi required outputs include the selected activation cache; frozen test updated and oversized/corrupt paths exercised. |
| Important 5: local-state owner skipped read mode/owner and schema validation | Fixed in `a71daf7`: `read_checked_private_file` enforces no-symlink/0600/owner; schemaVersion/platform/array schema validation added; core and doctor tests cover 0644 and schemaVersion 99. |
| Important 6: doctor followed symlinked `.polyorch/state` | Fixed in `d100270`/`a71daf7`: doctor uses real-dir checks for all inspected state/activation/runs bases; symlink matrix asserts read-only reporting. |
| Important 7: activation temp pruning missed writer temp names | Fixed in `a71daf7`: prune recognizes `.polyorch-write-exact-*` and `.tmp.` files; doctor ignores temp names; test asserts writer temp removal. |
| Proof gaps N1-N6/N8 | Addressed in `03ca31e`/`a71daf7`: forged marker, non-empty partial prefix, moved-workspace identity, commit-window/missing-backup, symlink matrix (runs/env-activation/local-state/prefix/cache/payload), non-vacuous stale prune fixture, schema/permission tests; env reuse is asserted in `g1a_review` env-install trace test. |

No Blocking/Important review findings remain open. Residual caveat: the optional real
dual-provider network smoke could not complete in this environment (see gate matrix);
all hermetic lanes and local D96 tests pass.

## Manual cleanup and CI cache contract

v1 has no destructive clean/GC command. Stop active runs first, then use these exact
manual actions:

| Path | Ownership / regeneration | Safe manual action |
|---|---|---|
| `.polyorch/state/deps/**` / `.polyorch/state/env/**` | PolyOrch completion/ownership markers (0600) | Keep while matching state exists; remove with its matching state root or rebuild |
| `.polyorch/deps/<provider>/<binding>/<toolchain>` | Provider materialized prefix for that toolchain | Remove only that leaf when its matching marker identifies it as owned; never delete a parent containing current toolchain children |
| `.polyorch/conan-home/<binding>/<toolchain>` | Provider materialized Conan home | Remove only that leaf with matching marker; `--locked` rebuilds it |
| `.polyorch/envs/conda/<env>` / `.pixi/envs/<env>` | Env provider materialized prefix | Remove only that env leaf (Pixi/`--locked` rebuilds it) |
| `.polyorch/cache/<provider>/<binding>/<toolchain>` | Download/build scratch cache | Safe to remove after stopping runs; rebuilt on demand |
| `.polyorch/env-activation/*.json` | Selected-env activation cache (0600) | Safe to remove; re-materialize to recreate |
| `.polyorch/runs/**` | Run logs/provenance history | Safe to archive/remove after stopping runs |
| `.polyorch/local-state.json` | Local plugin digests/fingerprints/deps tool records | Safe to remove; default run repopulates and plugin/lock checks may request re-verification |
| Markerless/unknown `.polyorch` paths | Legacy or manual data | **Do not delete automatically**; `doctor` reports them; move/rename manually or choose a new id |

CI cache contract: cache `.polyorch/cache` (and optionally prepared provider state)
with keys that include the workspace platform, provider/binding/toolchain identity and
env lock digests; never cache `.polyorch/workspace.lock` or `.polyorch/.tmp`; treat
copied `.polyorch` state from another workspace path as invalid because activation keys
include workspace root.

## Deferred items (unchanged from D96 plan)

- v1.1 explicit dry-run/scoped `state clean`/GC command using the same ownership rules.
- True temporary-area staging/atomic swap for future relocatable providers.
- Explicit shared/global dependency cache opt-in with digest validation.
- Versioned top-level state root for incompatible future layout changes.
- Public plugin state-root protocol (internal contract only in D96).
- Legacy unmarked state and historical activation entries require manual move/rename;
  v1 reports them via `doctor` and never deletes them automatically.
