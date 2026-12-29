# Local State Architecture Hardening Implementation Plan (D96)

> Note: `examples/cpp-deps` was later renamed to `examples/dependencies/`; commands below preserve the original path.

> **For agentic workers:** REQUIRED SUB-SKILL: Use `parallel-subagent-delivery`
> (recommended for multi-task dispatch) or `executing-plans` (inline) to
> implement this plan task-by-task after explicit user authorization. Steps use
> checkbox (`- [ ]`) syntax for tracking.
>
> **Status: implemented locally 2026-12-25** (D96 user-adjudicated 8/8 A;
> implementation commit `18346c4`; evidence
> [`../../governance/local-state-architecture-evidence.md`](../../governance/local-state-architecture-evidence.md)).

**Goal:** Make `.polyorch` local state reusable, fail-closed, crash-recoverable,
symlink-confined, observable, and provider-generic without changing existing
state path shapes, config/lock schema, or portable lock contents.

**Architecture:** Add local ownership/completion markers and rebuild journals
beside the existing paths, centralize `.polyorch/local-state.json` in one core
owner, expose a small internal provider state-root/required-output contract, and
route all PolyOrch-owned state paths through the existing fd-relative confinement
layer. Reuse valid state; rebuild stale state transactionally; report legacy
state without deleting it.

**Tech Stack:** existing Rust workspace (`polyorch-core`, `polyorch-providers`,
`polyorch-cli`, `polyorch-config`, `polyorch-lock`); existing `FsRoot`/openat
layer, `serde_json`, `flock` workspace lock; no new crates.

**Spec:** [`./DESIGN.md`](./DESIGN.md) (D96). D95 remains current baseline:
[`../deps-toolchain-revision/DESIGN.md`](../deps-toolchain-revision/DESIGN.md).

## Global Constraints

- Branch `next`; no push/public tag/release or remote CI claim; commits
  `git commit -s` with C9 shape (`type(scope): lowercase imperative`, <=72
  chars, body lines <=72); all tracked artifacts English (C4).
- No config schema, lock schema, or existing workspace-relative state path shape
  changes; portable lock stays free of host paths/executable/generated-profile
  digests; new metadata/markers are local-only.
- Keep explicit/no-silent-fallback rules: managed vcpkg only auto-ensured in
  default; `--locked` never downloads managed tools or rewrites portable lock;
  `--frozen` verifies only, never invokes provider tools/network or writes
  env/lock/local-state/activation state; read-only queries stay lock-free.
- Treat `.polyorch` as untrusted on access: no-follow confinement for every
  PolyOrch-owned path component; legitimate symlinks inside native dependency
  payload trees remain allowed. New private dirs `0700`, files `0600`.
- Native manifests/locks remain authoritative; one provider per binding and one
  deps binding per target/task; no new dependencies; no new `#[ignore]`.
- Keep provider task event sequence stable (`runStarted` ->
  `env-<id>`/`deps-<id>` -> `runFinished`), including reuse task events/logs.
- Test commands (run narrow tests while developing, then full gates):
  - `cargo test --locked -p polyorch-core -- --test-threads=1`
  - `cargo test --locked -p polyorch-providers --test dependency_providers -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test t2a2_deps -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test d82_env -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test d82_doctor -- --test-threads=1`
  - `cargo test --workspace --locked`
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`
  - `bash scripts/check.sh --strict` (must pass 38/38 with ignored
    `examples/*/.polyorch` state present), all six CI lanes, and
    `scripts/ci/test-deps-real.sh` for final evidence.
- Format only touched Rust files with `rustfmt --edition 2021`; never run
  workspace-wide `cargo fmt`. Do not hand-edit generated layers; sync via
  `python3 scripts/agents/agents-cli.py sync` and refresh context budget via
  `python3 scripts/context-budget-check.py --write`.

## Review Focus

These are the five highest-risk inputs/conditions the spec implies; each has a
pinned test in the owning task:

1. A restore/cleanup path encounters a symlink `.polyorch`, `runs`, lock file,
   Conan parent/home, activation cache, or local-state file; the outside target
   must remain byte/mode unchanged and the command must fail closed.
2. `--frozen` runs after a crash/interrupted rebuild leaves an empty/partial
   prefix and stale local-state fingerprint; it must fail instead of trusting
   directory existence.
3. A workspace has legacy siblings beside a new toolchain child, or a user names
   an env/toolchain like an old directory (`x64-linux`, `vcpkg`, `p`); new child
   creation must work while an unrecognized leaf collision is refused untouched.
4. An unrelated environment activation cache entry is added/removed while a
   dependency is frozen; frozen verification must remain valid, and changing the
   selected env record must invalidate it.
5. Host `VCPKG_DOWNLOADS`, `VCPKG_DEFAULT_BINARY_CACHE`, or cache-redirect
   variables are exported while using the system toolchain; dependency cache
   writes must still stay in workspace state, and `--locked` failures must leave
   prior prefix/home/local-state usable.

## File Structure

- Create `crates/polyorch-core/src/local_state.rs` (single local-state JSON owner:
  load/update/schema/unknown-field preservation/atomic private write).
- Create `crates/polyorch-core/src/state_fs.rs` (or extend `fs.rs`) for
  `.polyorch`-confined state paths and private-dir/file helpers.
- Create `crates/polyorch-providers/src/state_roots.rs` (`StateRootRole`,
  `StateRootSpec`, `StateRootKey`, `StateEntryMarker`, marker/journal helpers).
- Modify `crates/polyorch-providers/src/{dependency,lib,vcpkg,conan,pixi,conda,system}.rs`
  for state roots, required outputs, markers, activation key/prune, confinement,
  system cache isolation.
- Modify `crates/polyorch-cli/src/lockfile.rs` for reuse fast path, generic
  backup/journal/recovery, activation fingerprint scope, marker verification.
- Modify `crates/polyorch-cli/src/main.rs` for `doctor` checks, `init` gitignore,
  startup orphan reporting; `run.rs` for mutating startup recovery ordering.
- Modify `crates/polyorch-core/src/{provenance,scheduler}.rs` for confined private
  state/lock/run writes and `run_id` validation.
- Modify `scripts/gate-i18n.sh` for `.polyorch` skip + self-test.
- Modify tests: `dependency_providers.rs`, `t2a2_deps.rs`, `d82_env.rs`,
  `d82_doctor.rs`, relevant unit tests; add new focused tests where named below.
- Update docs: `docs/plans/deps-toolchain-revision/{DESIGN,PLAN}.md` supersede
  note, `docs/derived/{cli,environment,adapters}.md`,
  `examples/cpp-deps/README.md`, new
  `docs/governance/local-state-architecture-evidence.md`,
  `.agents/memorys/status.md`, `docs/plans/README.md`, diagnostics registry/docs
  when codes are added, generated context budget.

## Negative Proof Matrix

| # | Plant (temporary) | Expected red grep/test | Restore green |
|---|---|---|---|
| N1 | Change confined state helper to follow symlink / return non-follow error as success | Symlink escape test leaves outside target touched or returns success | Restored test passes; outside target unchanged |
| N2 | Make `--frozen` accept empty prefix when old local-state fingerprint matches | `frozen_rejects_partial_prefix_and_missing_marker` fails | Marker/required-output check passes |
| N3 | Remove reuse marker/fast-path check so fresh state re-materializes | Fake provider trace asserts second run invokes zero native materializations | Reuse fast path restores |
| N4 | Skip journal restore in mutating startup recovery | Interrupted-rebuild recovery test sees empty/partial live root | Recovery restores old roots/local-state |
| N5 | Restore whole-directory activation digest in env fingerprint | Unrelated activation cache add/delete freezes/fails test | Per-selected-env digest passes |
| N6 | Remove ownership marker guard before backup/move | Legacy leaf collision test overwrites/deletes legacy marker data | Guard fails `POLYORCH_LOCAL_STATE_UNRECOGNIZED` and preserves data |
| N7 | Restore ambient `VCPKG_DOWNLOADS`/`VCPKG_DEFAULT_BINARY_CACHE` copying in system provider | System cache isolation test observes host cache path | Workspace cache path restored |
| N8 | Remove unknown-field preservation or revert to duplicate writer | Local-state preservation/atomic-write test loses field | Single owner preserves field |
| N9 | Remove `.polyorch` from gate-i18n skip (or skip all CJK) | `gate-i18n.sh --self-test` / strict gate with local state fails | `.polyorch` ignored, outside planted CJK still fails |

---

### Task 1: Single local-state owner and provider state-root contract (D96 A8)

**Files:**
- Create: `crates/polyorch-core/src/local_state.rs`
- Create: `crates/polyorch-providers/src/state_roots.rs`
- Modify: `crates/polyorch-core/src/lib.rs`, `crates/polyorch-providers/src/lib.rs`
- Modify: `crates/polyorch-providers/src/{dependency,vcpkg,conan,pixi,conda,system}.rs`
- Modify: `crates/polyorch-cli/src/lockfile.rs` (plugin/dep-tool writers)
- Test: inline unit tests in `local_state.rs`/`state_roots.rs` plus existing
  provider/deps test modules.

**Interfaces:**
- Consumes: existing `polyorch_core::fs::FsRoot`, `polyorch_core::diag::{PolyError, Diagnostic}`.
- Produces:
  - `polyorch_core::local_state::load(root: &Path, error_code: &str) -> Result<Option<Map<String, Value>>, PolyError>`
  - `polyorch_core::local_state::update(root: &Path, platform: &str, error_code: &str, mutate: impl FnOnce(&mut Map<String, Value>)) -> Result<(), PolyError>`
  - `polyorch_providers::state_roots::{StateRootRole, StateRootSpec, StateRootKey}`:
    - `StateRootRole::{Prefix, Home, Cache, Work}`
    - `StateRootSpec { role: StateRootRole, path: String }`
    - `StateRootKey { provider: String, binding: String, toolchain: Option<String> }`
    - `StateRootKey::marker_rel(&self) -> String` -> `.polyorch/state/deps/<provider>/<binding>/<toolchain>.json` or `.polyorch/state/env/<provider>/<binding>.json`
  - `DependencyProvider::state_roots(&self, ctx: &RunContext) -> Vec<StateRootSpec>` (default empty)
  - `DependencyProvider::required_outputs(&self, ctx: &RunContext) -> Vec<String>` (default empty)
  - `EnvironmentProvider::state_roots(&self, ctx: &RunContext) -> Vec<StateRootSpec>` and `required_outputs` (default empty)
  - Provider implementations return existing paths unchanged: vcpkg prefix+cache,
    Conan prefix+home, Pixi `.pixi/envs/<env>`, Conda `.polyorch/envs/conda/<env>`,
    System empty.

- [x] **Step 1: Write failing core local-state tests**
  - Test missing file initializes schemaVersion 1/platform/default arrays;
    invalid JSON/object fails with the passed error code; unknown top-level and
    nested fields survive updates; legacy records without toolchain survive
    untouched; file mode is 0600 after update; repeated update preserves shape.
- [x] **Step 2: Run them and verify they fail before implementation**
  - `cargo test --locked -p polyorch-core local_state -- --test-threads=1`
- [x] **Step 3: Implement `local_state::{load,update}` and route all three existing
      writers through it; replace provider/lib local-state helpers without changing
      record shapes or legacy behavior.**
- [x] **Step 4: Write failing provider state-root tests**
  - Assert vcpkg state roots paths (`deps/vcpkg/fmt/pixi` prefix,
    `cache/vcpkg/fmt/pixi` cache), Conan prefix+home, Pixi env root, Conda env
    root, `StateRootKey::marker_rel` for deps vs env, and that `local-state.json`
    byte paths are unchanged after refactor.
- [x] **Step 5: Implement `state_roots.rs` and trait methods in providers; run**
  - `cargo test --locked -p polyorch-core local_state -- --test-threads=1`
  - `cargo test --locked -p polyorch-providers --test dependency_providers -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test t2a2_deps -- --test-threads=1`
- [x] **Step 6: Run negative proof N8 (revert to duplicate writer / drop
      unknown-field preservation, observe red, restore green)** and commit
  - `refactor(state): centralize local state and provider roots`

### Task 2: State-path confinement, private permissions, activation-read validation (D96 A4)

**Files:**
- Create/modify: `crates/polyorch-core/src/state_fs.rs` (or `fs.rs` helpers)
- Modify: `crates/polyorch-core/src/{provenance,scheduler}.rs`,
  `crates/polyorch-providers/src/{lib,dependency,vcpkg,conan,pixi,conda,system}.rs`,
  `crates/polyorch-cli/src/lockfile.rs`
- Modify diagnostics registry/docs/golden when adding codes:
  `docs/governance/diagnostics-registry.md`, schema/golden/fixture locations per
  existing diagnostics gate.
- Test: new focused tests in `crates/polyorch-cli/tests/t2a2_deps.rs` (or a new
  `crates/polyorch-cli/tests/local_state_security.rs`) and core unit tests.

**Interfaces:**
- Consumes: Task 1 `StateRootKey`/`local_state`; existing `FsRoot` openat helpers.
- Produces:
  - Confined state helpers in `polyorch_core::state_fs`:
    `ensure_private_state_dir(workspace_root, rel)` / `open_state_root(workspace_root)` /
    `write_private_state_file` / `rename_state_dir` / `remove_state_dir` that reject
    any symlink component for PolyOrch-owned paths.
  - Stable code `POLYORCH_LOCAL_STATE_UNSAFE_PATH` (symlink/escape refused);
    register it in the diagnostics registry/docs/golden in this task.
    (`POLYORCH_LOCAL_STATE_UNRECOGNIZED` is added in Task 6.)
  - Activation cache read validation: reject symlink/unsafe permissions/wrong
    owner; canonical/fd-validated PATH candidates.

- [x] **Step 1: Write failing symlink/confinement tests**
  - Plant symlinks at `.polyorch`, `.polyorch/runs`, `.polyorch/env-activation`,
    `.polyorch/local-state.json`, `.polyorch/workspace.lock`,
    `.polyorch/deps/vcpkg/fmt/pixi` parent/leaf, Conan parent/home, and an
    activation cache file. Run relevant CLI operations (doctor query for reads,
    build/run for writes); assert non-zero fail-closed diagnostic and that an
    outside victim directory/file has unchanged contents and mode. Verify a
    legitimate symlink inside a vcpkg installed payload still works/does not
    trip PolyOrch-owned path confinement.
- [x] **Step 2: Run and verify failure** (tests show current follows/truncates).
- [x] **Step 3: Route provenance/state/lock/activation/backup paths through
      confined helpers; replace `fs::copy` restore with atomic private write;
      remove symlink-following `WorkspaceLock` open; enforce 0700/0600.
- [x] **Step 4: Add activation cache permission/symlink/owner validation and
      run tests**
  - `cargo test --locked -p polyorch-core -- --test-threads=1`
  - `cargo test --locked -p polyorch-providers --test dependency_providers -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test t2a2_deps -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test d82_env -- --test-threads=1`
- [x] **Step 5: Run negative proof N1 (plant follow/ignore, see red, restore green)
      and commit**
  - `fix(state): confine local state paths and validate permissions`

### Task 3: Completion markers, reuse fast path, and frozen output verification (D96 A1)

**Files:**
- Create/modify: `crates/polyorch-providers/src/state_roots.rs` (marker structs
  and read/write helpers)
- Modify: `crates/polyorch-cli/src/lockfile.rs` (`process_providers`,
  `process_dependencies_selected`, `verify_locked` paths),
  `crates/polyorch-providers/src/{vcpkg,conan,pixi,conda}.rs`
- Test: `crates/polyorch-providers/tests/dependency_providers.rs`,
  `crates/polyorch-cli/tests/t2a2_deps.rs`, `crates/polyorch-cli/tests/d82_env.rs`.

**Interfaces:**
- Consumes: Task 1 `StateRootKey`/`state_roots`/`required_outputs`;
  Task 2 confined atomic state I/O.
- Produces:
  - `StateEntryMarker { schema_version: 1, layout_version: 2, provider, binding,
    toolchain: Option<String>, fingerprint, roots: Vec<StateRootSpec>,
    required_outputs: Vec<String>, completed_at: String }`
  - marker path = `StateRootKey::marker_rel()`; marker write only after native
    success + verify; marker read validates schema/layout/key/roots/fingerprint.
  - `provider_state_complete(provider, key, fingerprint, required_outputs) -> bool`
    (marker valid + every required output present/non-empty where specified).
  - Reuse path in `process_providers` and `process_dependencies_selected`:
    valid marker + fingerprint + required outputs -> call provider verification
    contributions or synthesize contributions without invoking native
    materialization; emit provider task success event with reuse log.
  - `--frozen`/`--locked` failure details include cause (`missing-marker`,
    `missing-required-output`, `fingerprint-mismatch`) using existing codes.

- [x] **Step 1: Write failing tests**
  - Replace fake provider trace test: first default run materializes, second
    default/locked run has zero native provider invocations but still emits
    provider task success events and correct environment/prefix contributions.
  - Frozen tests: empty prefix + valid old local-state fingerprint fails;
    missing marker fails; marker with missing required output fails; valid marker
    passes without invoking provider tool (including Pixi/Conda env reuse test).
  - Conan omitted-profile path: default then `--locked` succeeds via reuse/valid
    profile; missing/changed profile still fails until default explicit profile
    path; keep legacy expected behavior aligned with D95 evidence ruling.
- [x] **Step 2: Run and verify failure** (current code re-materializes/follows old
      checks; Conan locked fails).
- [x] **Step 3: Implement marker write/read and reuse fast path for dependency
      and Pixi/Conda env providers; preserve System provider behavior; keep
      event shapes stable.**
- [x] **Step 4: Implement required-output verification and cause details; run
      targeted tests**
  - `cargo test --locked -p polyorch-providers --test dependency_providers -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test t2a2_deps -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test d82_env -- --test-threads=1`
- [x] **Step 5: Run negative proofs N2 and N3; commit**
  - `feat(state): reuse complete state with local markers`

### Task 4: Conan locked fix and journaled rebuild/crash recovery (D96 A2)

**Files:**
- Modify: `crates/polyorch-cli/src/lockfile.rs` (`DependencyStateBackup` ->
  transaction journal), `crates/polyorch-cli/src/run.rs` startup recovery
  ordering, `crates/polyorch-providers/src/conan.rs` profile validation order.
- Test: `crates/polyorch-cli/tests/t2a2_deps.rs`,
  `crates/polyorch-providers/tests/dependency_providers.rs` (and optional new
  `t2a2_transaction.rs`).

**Interfaces:**
- Consumes: Task 1 state roots; Task 2 confined helpers; Task 3 marker/fingerprint.
- Produces:
  - Transaction journal JSON at `.polyorch/.tmp/tx-<provider>-<binding>-<key>.json`
    with `schemaVersion: 1`, key, roots, backupDir, oldLocalState copy, oldMarker,
    phase.
  - `recover_pending_transactions(root) -> Result<Vec<RecoveryOutcome>, PolyError>`
    invoked at mutating startup under `WorkspaceLock`; idempotent; read-only
    frozen/doctor never mutates; doctor reports orphan via Task 8.
  - `DependencyStateBackup` replacement/refactor using provider state roots;
    explicit restore errors; RAII Drop best-effort + startup authoritative; no
    hardcoded `provider == "conan"` root assumptions.
  - Conan locked profile behavior: valid generated profile validated before
    backup move or preserved through reuse; error still explicit when missing/
    changed.

- [x] **Step 1: Fix Conan failing test first**
  - Test default materialization (no explicit `profile`) then `--locked` build
    succeeds; mutate generated profile / remove profile while stale-locked path
    fails with explicit diagnostic; not covered by reuse fast path.
- [x] **Step 2: Write failing crash/transaction tests**
  - Simulate interruption after backup move/before marker commit by constructing
    fixture or injecting failpoint; next mutating command restores old
    prefix/home/local-state and removes journal/backup. Simulate orphan backup
    without journal; doctor reports (Task 8 test) and mutating startup reaps after
    ownership validation. Test restore error surfaces unchanged old state when
    feasible; vcpkg cache scratch not restored by rollback.
- [x] **Step 3: Implement journaled transaction + startup recovery; refactor
      backup roots to provider contract; surface restore errors.**
- [x] **Step 4: Run tests and negative proof N4; update related docs wording in
      code comments/hints (full docs Task 9)**
  - `cargo test --locked -p polyorch-providers --test dependency_providers -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test t2a2_deps -- --test-threads=1`
- [x] **Step 5: Commit**
  - `fix(state): journal dependency rebuilds and recover crashes`

### Task 5: Activation fingerprint scope and cache key/pruning (D96 A3)

**Files:**
- Modify: `crates/polyorch-providers/src/lib.rs` (`ActivationCacheKey`,
  `activation_cache_path`, `write_activation_cache`, `read_activation_cache`),
  `crates/polyorch-providers/src/{pixi,conda}.rs`
- Modify: `crates/polyorch-cli/src/lockfile.rs` (`ProviderRunResult`, env
  fingerprint computation, remove `env_activation_directory_digest`).
- Test: `crates/polyorch-cli/tests/t2a2_deps.rs`,
  `crates/polyorch-providers/tests/{pixi_provider,conda_provider}.rs`,
  `crates/polyorch-cli/tests/d82_env.rs`.

**Interfaces:**
- Consumes: Task 1 key/roots, Task 2 confined activation I/O, Task 3 markers.
- Produces:
  - `ProviderRunResult.activation_digest: Option<String>` (env providers return
    digest of selected activation record; dependency providers unchanged).
  - `ActivationCacheKey` adds `workspace_root: &Path`/`workspace_identity` and
    `platform: &str`; cache filename derivation includes them.
  - `write_activation_cache` prunes same-`(provider, manifest, lockfile,
    environment)` stale digest files and temp `.<name>.tmp.*` files; ignores dot
    temps on read; bounded read (<= 1 MiB) before digesting.
  - Dependency fingerprint uses selected env result's `activation_digest` +
    env delta; no whole-directory digest.

- [x] **Step 1: Write failing tests**
  - Create two env bindings/cache entries; adding or deleting an unrelated
    activation entry must not change dependency frozen verification. Changing the
    selected env record must invalidate frozen. Reusing activation cache after
    workspace path change must not accept old absolute paths. Stale same-identity
    file is pruned; temp files ignored; oversized record rejected.
  - Update old whole-directory digest test
    (`toolchain_env_activation_digest_invalidates_frozen_deps`) to selected-record
    semantics.
- [x] **Step 2: Run and verify failure.**
- [x] **Step 3: Implement per-env activation digest, key changes, pruning, bounded
      read; remove directory digest.**
- [x] **Step 4: Run targeted tests and negative proof N5**
  - `cargo test --locked -p polyorch-providers --test pixi_provider -- --test-threads=1`
  - `cargo test --locked -p polyorch-providers --test conda_provider -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test t2a2_deps -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test d82_env -- --test-threads=1`
- [x] **Step 5: Commit**
  - `fix(state): scope activation fingerprints to selected env`

### Task 6: Legacy ownership detection and safe cleanup behavior (D96 A5)

**Files:**
- Modify: `crates/polyorch-providers/src/state_roots.rs` (ownership classification),
  `crates/polyorch-cli/src/lockfile.rs` (pre-backup guard),
  `crates/polyorch-cli/src/main.rs` (diagnostics/hint), docs
  `examples/cpp-deps/README.md`/derived cleanup text (final sync Task 9).
- Test: `crates/polyorch-cli/tests/t2a2_deps.rs`,
  `crates/polyorch-providers/tests/dependency_providers.rs`.

**Interfaces:**
- Consumes: Task 1 markers/roots, Task 2 confinement, Task 3 marker validation.
- Produces:
  - `classify_state_path(...) -> Missing | Owned | Unrecognized/legacy` based on
    marker key/roots; parent dirs may contain legacy siblings; target leaf without
    valid marker is refused.
  - Stable diagnostic `POLYORCH_LOCAL_STATE_UNRECOGNIZED` with detail provider/
    binding/toolchain/path and cleanup hint; register in diagnostics registry and
    golden/fixtures.
  - Pre-backup guard refuses to move/delete an unrecognized live target; default
    creates new child when target leaf absent even if parent has legacy siblings.

- [x] **Step 1: Write failing tests**
  - Plant legacy `deps/vcpkg/fmt/x64-linux` and `vcpkg` siblings; materialize new
    `pixi` toolchain child (allowed) while legacy data remains untouched.
  - Configure env/toolchain id `x64-linux` colliding with legacy leaf; default/
    locked/frozen fail with `POLYORCH_LOCAL_STATE_UNRECOGNIZED`; legacy files remain
    byte-identical. Similar Conan home legacy `zlib/p` collision case.
  - Existing recognized state marker permits normal backup/rebuild.
  - Existing markerless D95 state path is refused as unrecognized in
    default/locked/frozen (no silent adoption/overwrite) with actionable hint.
- [x] **Step 2: Run and verify failure** (current code overwrites/backups legacy).
- [x] **Step 3: Implement ownership classification and guard; add diagnostic
      registry/golden updates.**
- [x] **Step 4: Run tests and negative proof N6**
  - `cargo test --locked -p polyorch-cli --test t2a2_deps -- --test-threads=1`
  - `cargo test --locked -p polyorch-providers --test dependency_providers -- --test-threads=1`
  - run diagnostics gate command (per `scripts/check.sh --list`/conventions).
- [x] **Step 5: Commit**
  - `fix(state): refuse unrecognized legacy state paths`

### Task 7: System-toolchain dependency cache isolation (D96 A6)

**Files:**
- Modify: `crates/polyorch-providers/src/system.rs`,
  `crates/polyorch-providers/src/vcpkg.rs` (cache env handling),
  `crates/polyorch-cli/src/lockfile.rs` (`provider_context_with_env` as needed to
  avoid ambient cache inheritance).
- Test: `crates/polyorch-providers/tests/dependency_providers.rs`,
  `crates/polyorch-cli/tests/t2a2_deps.rs`.

**Interfaces:**
- Consumes: Task 1 provider contexts/roots; Task 3 markers.
- Produces:
  - `SystemProvider` env delta keeps host tool discovery (`PATH`, tool roots)
    needed for system tools, but removes cache-location vars
    `VCPKG_DOWNLOADS`, `VCPKG_DEFAULT_BINARY_CACHE` (and does not pass other
    vcpkg cache-redirect vars like `VCPKG_BINARY_SOURCES`/asset cache vars) into
    dependency materialization.
  - vcpkg cache roots always resolve under workspace cache; explicit shared cache
    deferred.

- [x] **Step 1: Write failing test** exporting host `VCPKG_DOWNLOADS`,
      `VCPKG_DEFAULT_BINARY_CACHE`, `VCPKG_BINARY_SOURCES` while using system
      toolchain; assert provider command env/cache paths use workspace
      `.polyorch/cache/vcpkg/...` and host cache dirs remain untouched; retain
      test that `VCPKG_ROOT`/host PATH resolves vcpkg tool/root.
- [x] **Step 2: Run and verify failure.**
- [x] **Step 3: Implement removal/filtering of ambient cache vars in system
      provider and ensure vcpkg defaults win.**
- [x] **Step 4: Run tests and negative proof N7**
  - `cargo test --locked -p polyorch-providers --test dependency_providers -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test t2a2_deps -- --test-threads=1`
- [x] **Step 5: Commit**
  - `fix(deps): keep system vcpkg caches inside workspace`

### Task 8: Doctor observability, CI cache docs, init gitignore, gate skip, small fixes (D96 A7)

**Files:**
- Modify: `crates/polyorch-cli/src/main.rs` (`doctor` additive checks, `init`),
  `crates/polyorch-core/src/{provenance,state_fs}.rs` (`run_id` validation,
  temp naming), `scripts/gate-i18n.sh`,
  `docs/derived/{cli,environment,adapters}.md`,
  `examples/cpp-deps/README.md` (final sync may be Task 9 with docs).
- Test: `crates/polyorch-cli/tests/d82_doctor.rs`,
  `crates/polyorch-cli/tests/t2a2_deps.rs` (init/gate fixtures), core unit tests.

**Interfaces:**
- Consumes: Task 1 state roots/local-state, Task 2 confinement checks, Task 4
  journal/orphan paths, Task 5 activation entries, Task 6 legacy classifier.
- Produces:
  - `doctor` additive checks: `state-usage`, `state-legacy`, `state-tmp-orphans`,
    `state-permissions`/`state-symlinks`, `state-activation`, `state-local`,
    `runs-usage` (count/oldest); read-only/lock-free; never mutates; query schema
    golden updated if needed.
  - `polyorch init` writes `.gitignore` with `/.polyorch/\n` only when absent;
    never modifies existing file; tests cover absent/present cases.
  - `gate-i18n.sh` skips generated `.polyorch` directories; self-test verifies
    `.polyorch` CJK exempt while planted CJK outside still fails.
  - `run_id` rejects `.`/leading-dot/path edge names; activation temp names
    include pid+counter and are ignored; bounded digest size cap (from Task 5) if
    not already done.
  - Docs publish state ownership/regeneration/CI-cache table and safe legacy
    cleanup instructions; v1 no clean command clearly stated.

- [x] **Step 1: Write failing doctor/init/gate tests**
  - Fixture workspace with usage/legacy/tmp orphan/symlink/unparseable activation/
    busted local-state; doctor JSON reports expected additive checks and does not
    write or delete anything. `init` absent vs existing `.gitignore` behavior.
    `gate-i18n.sh --self-test` checks `.polyorch` skip and outside violation.
- [x] **Step 2: Run and verify failure.**
- [x] **Step 3: Implement doctor checks, init behavior, gate skip/self-test,
      small fixes; keep doctor query schema compatible.**
- [x] **Step 4: Run tests and negative proof N9**
  - `cargo test --locked -p polyorch-cli --test d82_doctor -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test d82_env -- --test-threads=1`
  - `bash scripts/gate-i18n.sh --self-test`
  - `bash scripts/check.sh --strict` (with ignored `.polyorch` present)
- [x] **Step 5: Commit**
  - `feat(state): add observability and state hygiene checks`

### Task 9: Docs/evidence reconciliation, final gates, fresh-context review (D96)

**Files:**
- Modify: `docs/plans/deps-toolchain-revision/{DESIGN,PLAN}.md` (already add D96
  supersede note during planning; finalize wording),
  `docs/derived/{cli,environment,adapters}.md`,
  `examples/cpp-deps/README.md`, `docs/plans/README.md`,
  `.agents/memorys/status.md`.
- Create: `docs/governance/local-state-architecture-evidence.md` with commits,
  test matrix, negative proofs N1-N9, smoke commands, review disposition, and
  deferred items.
- Update generated `docs/governance/CONTEXT-BUDGET.md` / `AGENTS.md` if needed via
  normal sync commands.

**Interfaces:**
- Consumes: all previous tasks completed and local tests green.
- Produces: docs matching implemented semantics; evidence record; final gate
  logs; fresh-context review disposition.

- [x] **Step 1: Reconcile docs**
  - Remove stale "staging + atomic replacement"/"stale-only"/frozen-writes/
    legacy-cleanup/provenance-smoke claims; state reuse marker/journal/
    confinement/legacy/system-cache/observability semantics and exact cleanup
    table; mark D96 implemented in plan index/status only after gates pass.
- [x] **Step 2: Run full verification and capture logs**
  - touched rustfmt checks; `cargo test --workspace --locked`; clippy;
    `bash scripts/check.sh --strict` with `.polyorch` local state present;
    all six CI lanes; `scripts/ci/test-deps-real.sh`; fixture doctor/example
    commands.
- [x] **Step 3: Write evidence doc with commit list, test matrix, N1-N9 negative
      proofs, deferred list, and honest environment caveats.**
- [x] **Step 4: Fresh-context read-only review of the whole branch; fix all
      Blocking/Important findings and record disposition.**
- [x] **Step 5: Final commit**
  - `docs(state): record D96 local-state evidence`

## Execution Handoff

Plan complete and saved to `docs/plans/local-state-architecture/PLAN.md`.
Please review the plan. Implementation requires explicit authorization first.
When authorized, choose the execution approach:

- **Subagent-driven** — fresh implementer per task + fresh reviewer before next
  task + whole-branch review (recommended: cross-module state/frozen/security
  surfaces with independent failure modes).
- **Native/inline** — implement all tasks in this session, then one fresh
  reviewer on the whole branch.

## Deferred Items (Explicit)

- v1.1: explicit dry-run/scoped `state clean` / GC command using the same
  ownership/detection rules.
- Future: true temporary area staging/atomic swap for relocatable providers.
- Future: explicit shared/global dependency cache opt-in with digest validation.
- Future: versioned top-level state root for incompatible layout changes.
- Future: public plugin state-root protocol (internal contract only in D96).
- Existing historical activation entries / legacy layout dirs are reported and
  left for manual cleanup; v1 does not auto-delete them.
