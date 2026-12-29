# Local State Architecture Hardening Design (D96)

> Note: `examples/cpp-deps` was later renamed to `examples/dependencies/`; commands below preserve the original path.

> **Status: implemented locally 2026-12-25** (user-adjudicated one by one on
> 2026-12-25, 8/8 A; implementation commit `18346c4`; evidence
> [`../../governance/local-state-architecture-evidence.md`](../../governance/local-state-architecture-evidence.md)).
> D96 qualifies D95 ([`../deps-toolchain-revision/DESIGN.md`](../deps-toolchain-revision/DESIGN.md))
> for dependency-state reuse/frozen completeness, rebuild transactions and crash
> recovery, activation fingerprint scope, state-path trust boundaries, legacy
> state handling, system-toolchain cache isolation, v1 observability, and provider
> state-root/local-state ownership. See [`./PLAN.md`](./PLAN.md) for task order,
> tests, and negative proofs.

## Scope

In scope:

- Local runtime state under `.polyorch/` for dependency providers, environment
  providers, local-state JSON, activation cache, run logs/provenance, build
  outputs, workspace lock, and transaction/backup leftovers.
- State-root metadata and completion/ownership markers local to the workspace;
  no host path or local digest moves into the portable `polyorch.lock`.
- Default / `--locked` / `--frozen` reuse, verification, rebuild, and crash
  recovery semantics.
- State-path confinement and private-permission rules for PolyOrch-owned paths.
- Legacy layout detection/reporting and safe manual-cleanup documentation.
- `doctor`/status observability and CI cache contract documentation.
- Documentation drift corrections and regression/negative-proof coverage for the
  expert-panel findings and no-contest bugs.

Out of scope:

- New destructive clean/GC command in v1 (deferred to v1.1).
- Public plugin state-root protocol (internal contract only).
- Versioned top-level state root / incompatible layout migration (deferred to a
  future incompatible layout change).
- True temporary-prefix staging for providers whose generated files embed
  absolute paths (future only for relocatable providers).
- Shared/global dependency cache backend (future explicit opt-in only).
- Config schema, portable lock schema, or existing workspace-relative state path
  changes.

## Binding Decisions (D96, 8/8 A)

| # | Decision | Ruling |
|---|---|---|
| A1 | Reuse and frozen completeness | Reuse requires fingerprint match **and** a local completion marker **and** provider-required outputs. Fresh state skips native provider materialization. `--locked`/`--frozen` verify marker plus key outputs, not only directory existence plus metadata. Markers/version schemas are local-only. |
| A2 | Rebuild transaction and crash recovery | Keep backup/move-aside plus in-place materialization for providers whose output embeds absolute paths, but make it recoverable and honest: transaction journal, error-reporting restore, startup recovery for mutating commands, orphan `.tmp` cleanup/reporting, and docs that do not claim atomic directory replacement. |
| A3 | Activation fingerprint scope | Dependency fingerprints bind only the selected environment/toolchain activation record/digest, never the contents of the whole `.polyorch/env-activation/` directory. Validate workspace/platform identity and prune unreachable entries. |
| A4 | State-path trust boundary | Treat `.polyorch` as untrusted on access. All PolyOrch-owned state path components are opened with no-follow fd-relative confinement (reuse `FsRoot`/`openat`), reject symlink parents/leaves, use uniform private permissions, and validate activation-cache read permissions/owner/non-symlink. Symlinks inside native provider payload trees remain allowed. |
| A5 | Legacy layout handling | Do not auto-delete legacy dirs. New state carries ownership/completion markers; an existing unrecognized/legacy path is reported and never overwritten or deleted as PolyOrch state. `doctor` lists legacy/unknown paths and sizes; cleanup docs name exact safe items and forbid deleting parents containing current toolchain children. Versioned state root deferred. |
| A6 | System-toolchain cache isolation | System toolchain may resolve tools/compilers from host PATH, but dependency download/binary-cache locations stay under workspace `(provider, binding, toolchain)` state. Ambient vcpkg cache-location variables are not implicitly inherited. Shared/global cache is explicit opt-in later. |
| A7 | v1 cleanup/observability | v1 adds no destructive clean/GC command. Extend `doctor`/status with per-area disk use, legacy/unknown paths, orphan `.tmp` backups, permission/symlink/local-state anomalies, run count/age, and docs/CI cache contract. Explicit dry-run/scoped cleanup is deferred to v1.1 and reuses the same detection rules. |
| A8 | Provider state-root and local-state ownership | Add a small internal provider state-root contract (`prefix`/`home`/`cache`/`work` keyed by provider/binding/toolchain for deps and provider/binding for envs) consumed by generic backup/fingerprint/verify/doctor/cleanup. Consolidate `.polyorch/local-state.json` read-modify-write into one owner module with schema validation, unknown-field preservation, and atomic writes. Existing paths/config/lock shapes stay unchanged; no public plugin protocol. |

No-contest implementation items from the expert panel (part of this design, not
separate adjudications):

- Fix the Conan omitted-profile `default -> --locked` backup bug.
- Reconcile DESIGN/derived/example docs with the adjudicated semantics.
- Add negative proofs for symlink escape, frozen partial prefix, unrelated
  activation changes, transaction crash recovery, legacy leaf collision, system
  cache isolation, and local-state field preservation.

## Target State Model

### 1. State roots and ownership metadata (A8, A1, A5)

Existing provider paths stay unchanged:

- vcpkg prefix `.polyorch/deps/vcpkg/<binding>/<toolchain>/`; cache
  `.polyorch/cache/vcpkg/<binding>/<toolchain>/`.
- Conan prefix `.polyorch/deps/conan/<binding>/<toolchain>/`; home
  `.polyorch/conan-home/<binding>/<toolchain>/`.
- Pixi env `.pixi/envs/<environment>/`; Conda env
  `.polyorch/envs/conda/<environment>/`.

Add one local metadata namespace and one transaction namespace:

```text
.polyorch/
  state/
    deps/<provider>/<binding>/<toolchain>.json     # dependency ownership/completion
    env/<provider>/<binding>.json                  # environment ownership/completion
  .tmp/
    tx-<provider>-<binding>-<toolchain-or-env>.json # active rebuild journal
    deps-backup-.../                                # backup payload while tx active
```

- `StateRootKey { provider, binding, toolchain: Option<String> }` names an
  entry. Dependency providers use `Some(effective_toolchain)`; environment
  providers use `None` (binding is the env binding id). Marker path is derived
  from this key; no provider-specific path logic lives in generic backup/doctor
  code.
- `StateRootSpec { role, path }` describes workspace-relative roots
  (`StateRootRole::{Prefix, Home, Cache, Work}`). Existing paths are returned
  verbatim; `path` is validated as workspace-relative.
- Providers expose `state_roots(&self, ctx) -> Vec<StateRootSpec>` and
  `required_outputs(&self, ctx) -> Vec<String>` (workspace-relative paths).
  Examples: vcpkg requires `<prefix>/vcpkg/status` (regular non-empty file) and
  `<prefix>/<triplet>` directory; Conan requires `<prefix>/conan_toolchain.cmake`
  and the generated-profile check when profile is omitted; Pixi requires its env
  prefix plus valid activation cache; Conda requires its env prefix.
- Marker JSON fields: `schemaVersion: 1`, `layoutVersion: 2`, `provider`,
  `binding`, `toolchain` (nullable), `fingerprint`, `roots` (role + path),
  `requiredOutputs`, `completedAt`. Written atomically with private permissions
  only after native materialization and verification succeed.
- Ownership rule: an existing root path is **owned** only when the marker for
  the same key exists, parses, matches the root path list, and lists a complete
  state; otherwise it is **unrecognized/legacy**. Parent dirs may contain legacy
  siblings and a new toolchain child (for example
  `.polyorch/deps/vcpkg/fmt/x64-linux` beside `.polyorch/deps/vcpkg/fmt/pixi`);
  a parent without a marker does not block creating a new child, but an existing
  target leaf without a valid ownership marker is refused, never overwritten or
  deleted. Refusal uses a stable diagnostic (`POLYORCH_LOCAL_STATE_UNRECOGNIZED`)
  with provider/binding/toolchain/path detail and cleanup hint; diagnostics
  registry/golden/fixtures stay in sync.

### 2. Reuse and mode matrix (A1, A2)

| Situation | default | --locked | --frozen |
|---|---|---|---|
| Marker + fingerprint + required outputs valid | reuse existing contributions; emit provider task success with reuse log; no native materialize | same reuse path; lock unchanged | verify marker + outputs; reuse contributions; no tool/network/state write |
| Marker missing / fingerprint mismatch / required output missing | materialize inside journaled transaction, verify, write marker + state | same, never touches portable lock or downloads managed tools; old state preserved on failure | fail verify-only (`POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED`) with cause detail/hint |
| Existing target leaf unrecognized and no valid marker | fail `POLYORCH_LOCAL_STATE_UNRECOGNIZED`; do not delete | same | fail; do not delete |
| Orphan transaction from prior crash | recover under workspace lock before provider phase | recover under workspace lock before provider phase | report/fail without mutation (doctor reports orphan) |

- Reuse applies to dependency providers and Pixi/Conda environment providers;
  the in-memory/system env provider remains unchanged.
- Provider task lifecycle (`runStarted` -> `env-<id>`/`deps-<id>` provider tasks
  -> `runFinished`) and NDJSON event shapes remain stable. Reuse logs state that
  existing complete state was reused; rebuild logs the cause (fingerprint,
  marker, legacy, toolchain).
- `--frozen` remains read-only: no recovery mutation, no provider tool, no
  network, no lock/local-state/activation writes. Mutating `default`/`--locked`
  runs perform startup recovery under `WorkspaceLock`; `doctor` only reports.

### 3. Rebuild transaction and crash recovery (A2)

Transaction for one state key:

1. Compute fingerprint and roots from the provider contract. Validate that any
   existing live root is owned; compute required backup moves.
2. Atomically write `.polyorch/.tmp/tx-<...>.json` containing key, roots, backup
   dir, phase (`prepared`), old local-state copy path, and old marker path.
3. Move existing live roots into `.tmp/deps-backup-.../`; remove old completion
   marker (or mark incomplete) so partial live state cannot be accepted as
   complete.
4. Materialize natively at final paths with a clean provider env; verify native
   success; write completion marker atomically; update local-state through the
   single owner.
5. Commit: remove backup dir and journal atomically-ish; failures during cleanup
   are reported, not silently ignored.

On any returned error: restore roots and local-state, remove any new marker, and
remove journal/backup; restore failures surface a diagnostic and do not claim
success. On crash/panic/SIGKILL: mutating startup scans `.tmp/tx-*.json` under
`WorkspaceLock`; if a complete valid marker exists for the journal key and
required outputs exist, remove the backup/journal as committed; otherwise restore
backup roots + local-state copy, remove marker, and remove backup/journal.
Orphan backup dirs without a journal are reported by `doctor` and reaped only by
a mutating run after ownership validation. Provider downloads/binary-cache
scratch remain regenerable and are not restored by rollback.

### 4. Activation fingerprint scope (A3)

- Remove whole-directory `env_activation_directory_digest`.
- Each environment provider result carries an activation identity/digest derived
  from the selected activation record for that binding; dependency fingerprints
  include only the toolchain env's returned activation digest plus env delta.
- `ActivationCacheKey` includes workspace identity and platform in addition to
  provider/manifest/lockfile/environment/digests. Cache writes prune sibling
  records with the same `(provider, manifest, lockfile, environment)` identity
  and older digest; temporary `.<name>.tmp.*` files are ignored by reads and
  pruned; reads/writes stay confined and private (A4).
- Existing historical activation entries for other identity tuples may remain;
  `doctor` reports stale/legacy activation entries; explicit cleanup stays
  manual in v1.
- Unrelated env materialization, cache deletion of stale files, or workspace
  path changes must not make an otherwise-valid dependency frozen verification
  fail; changing the selected env record still invalidates it.

### 5. State-path trust boundary (A4)

- New core helper module (worker may name it `state_fs`/`local_state`) uses
  `FsRoot`/`openat` (including `O_NOFOLLOW` and beneath-root protection) for
  every PolyOrch-owned state path component below the workspace root:
  `.polyorch`, `state`, `.tmp`, `runs`, `env-activation`, `workspace.lock`,
  `local-state.json`, deps/conan-home/cache roots, provider prefix/home, and
  activation cache files.
- Any symlink in a PolyOrch-owned component fails closed with stable
  diagnostic `POLYORCH_LOCAL_STATE_UNSAFE_PATH`; target outside the workspace is
  never chmodded, truncated, written, renamed, or removed. `restore` replaces
  `fs::copy` with atomic private write. `WorkspaceLock` opens/creates without
  following symlinks.
- Dependency payload trees may contain legitimate native symlinks; confinement
  protects PolyOrch-owned path resolution and top-level state operations, not
  the internal contents produced by native tools.
- All PolyOrch-owned state dirs are `0700` and files `0600` (root `.polyorch`
  and subdirs included); ownership/mode checks are enforced on read for
  activation cache and local-state. `doctor` reports anomalies.

### 6. Local-state single owner and provider state-root implementation (A8)

- Add `polyorch_core::local_state` (or equivalent single module) owning:
  `load(root, error_code) -> Result<Option<Map<String, Value>>, PolyError>` and
  `update(root, platform, error_code, mutate) -> Result<(), PolyError>`.
  Behavior: missing file initialises `schemaVersion: 1`, `platform`,
  `tools/providers/plugins` defaults; invalid JSON/object/schema fails with
  caller-visible error code; unknown fields preserved; writes are atomic
  `0600` through the confined state path; no caller-specific duplicate writers.
  Callers continue to hold `WorkspaceLock` around mutations.
- Replace the three writers (`dependency.rs::update_local_state`,
  `lockfile.rs::write_local_state_plugins`, `write_local_state_dep_tool`) with
  this module; keep existing on-disk record shapes and legacy record
  preservation/ignore behavior unchanged.
- Add internal `state_roots`/`required_outputs` provider contract as in section
  1; generic backup/fingerprint/verify/doctor/cleanup consume it instead of
  hardcoding `provider == "conan"` / `"vcpkg"` paths.

### 7. System-toolchain cache isolation (A6)

- `SystemProvider` keeps host PATH/compiler/tool discovery (`VCPKG_ROOT` root
  discovery remains explicit/tool-root) but does not copy ambient cache-location
  variables (`VCPKG_DOWNLOADS`, `VCPKG_DEFAULT_BINARY_CACHE`, and any other
  cache-redirect variables such as `VCPKG_BINARY_SOURCES`/asset cache variables)
  into dependency materialization. Dependency cache roots always resolve to
  `.polyorch/cache/<provider>/<binding>/<toolchain>/`.
- Add a documented internal allowlist for system env propagation and tests that
  export host redirect variables and assert workspace cache use; shared cache is
  explicit opt-in later.

### 8. Legacy handling and observability (A5, A7)

- Legacy/unrecognized existing roots are reported, not mutated. `doctor` adds
  additive checks (no schema reset): `state-usage` per area (`.polyorch/deps`,
  `conan-home`, `cache`, `env-activation`, `state`, `build`, `runs`, `.tmp`),
  `state-legacy` (unrecognized legacy files/dirs), `state-tmp-orphans`
  (tx/backup remnants), `state-permissions`/`state-symlinks`,
  `state-activation` (unparseable/stale entries), `state-local` (parse/schema),
  and run count/oldest age. Doctor remains read-only/lock-free and never
  deletes.
- Documentation publishes one ownership/regeneration/CI-cache table covering all
  `.polyorch` entries: cache `.polyorch/cache/**` only in CI by default; exclude
  `runs/`, `.tmp/`, `local-state.json`, `state/`, `env-activation/`; explicitly
  warn that restored cache/state must be treated as untrusted and validated by
  markers/confined paths.
- v1 has no destructive clean command. v1.1 may add dry-run/scoped
  `state clean` using the same ownership markers and detection rules.
- `polyorch init` creates `.gitignore` with `/.polyorch/` only when the file is
  absent; it never rewrites an existing `.gitignore`.
- `gate-i18n` skips generated `.polyorch` directories (ignored runtime state) so
  local example state cannot make governance gates red; gate self-test keeps a
  planted violation outside `.polyorch` failing.

### 9. Small fixes included in this plan

- Conan generated-profile behavior under `--locked` matches the D96 evidence
  ruling: an omitted profile after a valid default materialization works under
  `--locked` (reuse/valid-profile path); missing/changed generated profile still
  fails until default materializes or explicit profile is configured.
- `run_id` validation rejects `.` and leading-dot/path-separator edge names;
  activation temp names include process+counter and are ignored by digests/cache
  scans with a bounded file-size cap for digest reads.
- Doc/evidence drift from the expert panel is corrected (atomic wording,
  stale-only wording, frozen write wording, smoke/provenance claims, explicit
  deferred items).

## Acceptance Criteria

1. Fresh valid dependency/env state is reused without invoking native provider
   tools; second run has no provider materialization and still emits stable
   provider task events.
2. `--frozen` rejects empty/partial prefixes, missing markers, missing required
   outputs, and fingerprint/marker mismatches; never writes or invokes tools.
3. Rebuild interruption leaves recoverable old state: next mutating run restores
   old roots/local-state from journal/backup; orphan `.tmp` is reported by doctor
   and cleaned only by mutating recovery.
4. Symlink plants on `.polyorch` and all PolyOrch-owned parent/leaf/file paths
   fail closed without touching outside targets; legitimate symlinks inside
   provider payload trees do not break materialization.
5. Unrelated env activation changes/deletions no longer invalidate another
   dependency's frozen fingerprint; changing the selected env's activation does.
6. Legacy sibling dirs do not block new toolchain child creation; leaf collision
   with an unrecognized legacy dir fails with `POLYORCH_LOCAL_STATE_UNRECOGNIZED`
   and preserves legacy data.
7. Host `VCPKG_DOWNLOADS`/`VCPKG_DEFAULT_BINARY_CACHE`/cache-redirect variables
   do not redirect system-toolchain dependency caches outside workspace state.
8. Local-state has one writer; unknown fields and legacy records are preserved;
   `doctor` reports usage/legacy/orphan/permission/symlink/local-state/run info
   without mutating; `gate-i18n` ignores `.polyorch` while still failing a
   planted outside violation.
9. Docs/evidence match implemented semantics; workspace tests, clippy,
   `check.sh --strict` on clean tree (with local state present), CI lanes, and
   real smoke pass; no schema/lock/config shape changes; no new dependencies or
   `#[ignore]`.

## Migration and Compatibility

- Existing workspace paths stay unchanged; new metadata/transaction dirs are
  additive. Existing D95 state paths have no D96 ownership/completion marker and
  are therefore treated as unrecognized/legacy by rule (D96 A5): default,
  locked, and frozen refuse to overwrite or delete them and return
  `POLYORCH_LOCAL_STATE_UNRECOGNIZED` with an actionable hint. Users remove or
  rename the old path (or choose a new toolchain/binding id), then a default or
  locked run materializes the D96 state and writes markers. No automatic
  deletion or silent marker adoption is added; the example workspace's current
  D95 state requires this documented manual step (or a clean rebuild).
- Historical activation entries remain ignored/reported; same-identity stale
  entries are pruned on writes. Legacy vcpkg/Conan dirs remain untouched.
- v1.1/future deferred items: explicit `state clean`/GC, relocatable-provider
  true staging, explicit shared cache, versioned top-level root, public plugin
  state-root protocol.

## Documentation Update Map

- `docs/plans/deps-toolchain-revision/{DESIGN,PLAN}.md`: D96 partial-supersede
  note pointing here; no D95 implementation claims rewritten as done.
- `docs/derived/{cli,environment,adapters}.md`: update stale wording once
  implemented; this plan's Task 9 synchronizes the final wording.
- `examples/cpp-deps/README.md`: safe legacy cleanup instructions and new state
  table once implemented.
- `docs/governance/` evidence doc for D96 implementation and review disposition.
- `.agents/memorys/status.md`, `docs/plans/README.md`, `CONTEXT-BUDGET.md`,
  generated layers as rules require.
