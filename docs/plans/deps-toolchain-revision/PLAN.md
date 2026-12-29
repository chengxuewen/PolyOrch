# Dependency State Isolation and TUI Environment Switching Implementation Plan (D95)

> Note: `examples/cpp-deps` was later renamed to `examples/dependencies/`; commands below preserve the original path.

> **For agentic workers:** execute inline (`executing-plans`) or dispatch via
> `parallel-subagent-delivery` only after explicit user authorization. Steps use
> checkbox (`- [ ]`) tracking.
>
> **Status: implemented locally 2026-12-25 (Tasks 1-4; D95); final gates/review
> evidence in [`../../governance/deps-toolchain-evidence.md`](../../governance/deps-toolchain-evidence.md).**
>
> **D96 qualification (2026-12-25, adjudicated 8/8 A, implemented locally in `18346c4`):**
> D96 ([`../local-state-architecture/DESIGN.md`](../local-state-architecture/DESIGN.md),
> [`../local-state-architecture/PLAN.md`](../local-state-architecture/PLAN.md))
> qualifies this plan for reuse/frozen completion markers, rebuild transaction
> and crash recovery (replacing the "staging + atomic replacement" wording with
> backup/journal/recovery), per-selected-env activation fingerprint scope,
> `.polyorch` state-path confinement, legacy ownership handling,
> system-toolchain cache isolation, v1 observability, and provider state-root /
> local-state ownership. D96 landed locally on 2026-12-25 and supersedes the
> D95 backup/atomic and fingerprint details described here; see
> [`../../governance/local-state-architecture-evidence.md`](../../governance/local-state-architecture-evidence.md).

**Goal:** Make dependency state safe across `system`/`pixi` toolchains, scope
execution materialization to referenced dependencies, keep `deps install` as
explicit prewarm, and add TUI session-level linked environment switching without
writing config files.

**Spec:** [`./DESIGN.md`](./DESIGN.md) (D95). D94 remains historical:
[`../deps-toolchain/DESIGN.md`](../deps-toolchain/DESIGN.md).

**Tech Stack:** existing Rust workspace (`polyorch-config`, `polyorch-providers`,
`polyorch-cli`, `polyorch-lock`), `ratatui`/`crossterm` TUI; no new crate.

## Global Constraints

- Branch `next`; no push/public release/remote CI claim; commits `git commit -s`
  with C9 shape (`type(scope): lowercase imperative`, <=72 chars); artifacts
  English (C4); no Chinese characters in tracked files.
- Config schema shape unchanged; lock schema shape unchanged; host paths and
  executable digests stay in `.polyorch/local-state.json`/provenance only.
- Explicit/no-silent-fallback preserved: managed vcpkg only ensured in default
  mode; `--locked` never downloads managed tools; `--frozen` never downloads,
  installs, invokes provider tools, or writes env/lock/state (read-only verify).
- Keep native manifests/locks authoritative; no new lockfile/provider semantics;
  single provider per binding and single deps binding per target/task.
- No new dependencies; no new `#[ignore]`; keep model-pinned archive/tar safety
  and fd-relative confinement rules; TUI config remains read-only (no config
  writes).
- Provider events remain `runStarted` -> `env-<id>`/`deps-<id>` provider tasks ->
  `runFinished`; native output streams live as `taskLog`; only selected deps are
  materialized during execution.
- Test commands:
  - `cargo test --locked -p polyorch-providers --test dependency_providers -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli --test t2a2_deps -- --test-threads=1`
  - `cargo test --locked -p polyorch-cli -- --test-threads=1`
  - `cargo test --workspace --locked`
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`
- Final gates before any completion claim: touched-file `rustfmt --check`,
  workspace tests, clippy, `bash scripts/check.sh --strict` on clean tree (move
  ignored example `.polyorch` dirs away only if needed and restore), all six CI
  lanes, real smoke, and evidence update with negative proofs.

## File Structure

- Modify `crates/polyorch-providers/src/dependency.rs` — prefix/state path helpers
  with toolchain dimension; fingerprint/state metadata helpers.
- Modify `crates/polyorch-providers/src/vcpkg.rs` — binding+toolchain cache roots,
  explicit `--x-buildtrees-root`/`--x-packages-root` (and downloads/binary cache
  stays workspace-local), tool-root immutability, fingerprint checks.
- Modify `crates/polyorch-providers/src/conan.rs` — binding+toolchain home,
  generated profile record toolchain context and invalidation, fingerprint checks.
- Modify `crates/polyorch-cli/src/lockfile.rs` — provider result/toolchain state,
  staging/atomic replace, target-scoped provider helpers, local-state records.
- Modify `crates/polyorch-cli/src/run.rs` — active-plan dependency selection,
  provider phase inputs, shared binding materialization, event/task behavior.
- Modify `crates/polyorch-cli/src/main.rs`, `doctor`/query/status paths —
  effective toolchain/state metadata and diagnostics.
- Modify `crates/polyorch-cli/src/tui_action.rs`, `tui_exec.rs`,
  `tui_fullscreen.rs`, `tui_fullscreen/tests.rs`, `tests/tui_exec.rs` — session
  env/toolchain override, Activate/Reset actions, refresh/effective child args.
- Modify tests: `crates/polyorch-providers/tests/dependency_providers.rs`,
  `crates/polyorch-cli/tests/{t2a2_deps,d82_doctor,tui_exec}.rs`, config/TUI tests
  as migration requires.
- Update `examples/cpp-deps/README.md`, `scripts/ci/test-deps-real.sh`,
  `docs/derived/{cli,environment}.md`, `.agents/memorys/status.md`, and
  `docs/governance/deps-toolchain-evidence.md` (or a linked revision evidence
  section/doc).

## Migration Matrix

| Existing surface | Migration |
|---|---|
| Existing `.polyorch/deps/<provider>/<binding>` and `.polyorch/conan-home/<binding>` dirs | Not deleted automatically; new layout built on default/locked; frozen requires new layout; document manual cleanup. |
| `deps.vcpkg`/`deps.conan` tests asserting `.polyorch/deps/<provider>/<id>` paths | Update expected paths to include effective toolchain id; add system/pixi isolation assertions; keep legacy-compat behavior tests clear. |
| `vcpkg` tests that assert `VCPKG_INSTALLED_DIR`/prefix | Update to binding+toolchain cache/prefix; assert managed tool root has no new `buildtrees`/`packages`. |
| Conan tests asserting `.polyorch/conan-home/<id>` and profile digest records | Update path and record shape additively (toolchain/fingerprint); add switch-toolchain invalidation tests; preserve explicit-profile priority tests. |
| `deps_install_prewarms_initializes_and_emits_events` and provider-failure tests | Keep `deps install` no-arg all-deps behavior; update path/event expectations only; add build-target-scoped test where unreferenced dependency failure does not trigger. |
| TUI action-count/registry tests | Add `env.activate` and conditional `env.reset` actions; migrate exact action ids/order/count assertions and palette/footer tests. |
| `child_args` tests | Add effective session overrides; assert `--env` + `--toolchain` both forwarded after Activate and restored/omitted or startup flags after Reset. |
| Docs tables/list markers | Update CLI/TUI docs and examples; run doc/example/conventions checks. |

---

### Task 1: Toolchain-scoped dependency state, caches, and fingerprints

**Files:** `crates/polyorch-providers/src/{dependency,vcpkg,conan}.rs`,
`crates/polyorch-cli/src/lockfile.rs`, local-state helpers, tests.

**Interfaces:**
- `dependency_prefix_rel(provider, binding_id, toolchain_id)` (and matching home/
  cache roots) returns binding+toolchain scoped paths.
- Local-state dependency state record stores layout version, provider, binding id,
  effective toolchain id, manifest/lock/profile digests, triplet, tool identity,
  and env activation digest when available.
- Provider verify/materialize compare/update the record; mismatch is detectable
  before reuse.

- [x] **Step 1: Write failing provider/CLI tests** for binding+toolchain isolation
  (system vs pixi distinct prefix/home/cache), explicit `conan_home` resolving to
  `<conan_home>/<toolchain-id>`, vcpkg buildtrees/packages under workspace cache and
  managed tool root unchanged, Conan generated profile invalidation across toolchain
  change, fingerprint mismatch detection, composite `(provider, id, toolchain)`
  local-state records across switch-and-switch-back, legacy record ignore/preserve,
  and unrelated local-state field preservation.
- [x] **Step 2: Run tests and verify red.**
  `cargo test --locked -p polyorch-providers --test dependency_providers -- --test-threads=1`
  and `cargo test --locked -p polyorch-cli --test t2a2_deps -- --test-threads=1`.
- [x] **Step 3: Implement path helpers, fingerprint records, vcpkg root flags, and
  Conan home/profile context.** Keep explicit profile priority, ambient isolation,
  symlink rejection, and portable lock unchanged.
- [x] **Step 4: Run tests and verify green; update existing path assertions.**
- [x] **Step 5: Commit** `feat(deps): isolate dependency state by toolchain`.

### Task 2: Mode semantics, staged locked rebuild, and materialization scope

**Files:** `crates/polyorch-cli/src/{lockfile,run,main}.rs` and CLI/provider tests.

**Interfaces:**
- Materialization plan helper receives the active resolved dependency binding set
  for execution; `deps install` without ids passes all configured deps and with
  ids passes the subset.
- Staged materialization helper writes to a private sibling temp dir, verifies,
  then atomically replaces target state; errors restore/preserve old state and
  clean temp.
- Mode policy: default rebuilds stale; locked stages/rebuilds stale within locked
  rules without lock write or managed tool download; frozen verifies only.

- [x] **Step 1: Write failing tests** for: cpp_conan target does not materialize
  unreferenced fmt or its toolchain env; selected deps still materialize their own
  toolchain env; shared binding materialized once for two targets; needs does not
  propagate deps env; `deps install` no-arg still materializes all deps and subset
  only selected deps + their toolchain envs; locked stale fingerprint rebuild
  succeeds atomically; locked rebuild failure preserves old state; frozen mismatch
  fails; managed tool missing under locked fails without download.
- [x] **Step 2: Run tests and verify red.**
- [x] **Step 3: Implement active-plan selection, staging/replace, and mode
  policy.** Preserve event/task ids and live log streaming for selected deps only.
- [x] **Step 4: Run provider/CLI tests and full workspace tests.**
- [x] **Step 5: Commit** `fix(deps): scope materialization and stage locked rebuild`.

### Task 3: TUI session env/toolchain activation and reset

**Files:** `crates/polyorch-cli/src/tui_action.rs`, `tui_exec.rs`,
`tui_fullscreen.rs`, `tui_fullscreen/tests.rs`, `tests/tui_exec.rs`.

**Interfaces:**
- Effective flags resolve `session override > startup flags > config defaults`.
- `env.activate` on Environment nodes sets linked session env+toolchain override;
  selecting an id equal to both startup env and startup toolchain defaults clears
  the override instead of storing an equal-value override. `env.reset` clears any
  explicit session override and is enabled while override exists (environment-node
  action/palette/footer/tests).
- Refresh uses effective flags for list/graph/doctor; child execution args use
  effective `--env`/`--toolchain`; running disables activate/reset; no config
  writes; Details/active markers show override/session state and refreshed doctor
  hints remain visible.

- [x] **Step 1: Write failing unit/PTY tests** for linked activate args/markers,
  equal-to-startup-default activation clearing the override, doctor/list refresh
  and hint visibility, reset returning to startup default, exit restoration,
  running-action disablement, and no config file mutation.
- [x] **Step 2: Run tests and verify red.**
  `cargo test --locked -p polyorch-cli --test tui_exec -- --test-threads=1`.
- [x] **Step 3: Implement session override state, actions, refresh, details, and
  effective child args.** Keep sanitization and terminal lifecycle contracts.
- [x] **Step 4: Run CLI/TUI tests and clippy.**
- [x] **Step 5: Commit** `feat(tui): switch session env and toolchain`.

### Task 4: Docs, evidence, smoke, negative proofs, and final gates

**Files:** `docs/derived/{cli,environment}.md`, `examples/cpp-deps/README.md`,
`scripts/ci/test-deps-real.sh`, `docs/governance/deps-toolchain-evidence.md`
(or dedicated revision evidence), `.agents/memorys/status.md`.

- [x] **Step 1: Update docs/README** with new layout, flags, TUI Activate/Reset,
  mode matrix, target-scoped execution vs explicit `deps install`, cleanup
  guidance, and legacy layout note; sync generated context if needed.
- [x] **Step 2: Extend real smoke** to verify system/pixi switching, buildtrees/
  packages staying out of tool root, locked rebuild/frozen verify, and TUI/CLI
  effective flags where scriptable.
- [x] **Step 3: Run negative proofs** and record plant->red->restore->green for:
  removing toolchain path isolation, ignoring fingerprint mismatch, restoring
  all-deps execution loop, removing vcpkg buildtrees/packages redirect, removing
  TUI linked toolchain switch, allowing frozen rebuild/mutation.
- [x] **Step 4: Run final gates** (fmt, workspace tests, clippy,
  `check.sh --strict`, six lanes, real smoke, doc/context checks).
- [x] **Step 5: Fresh-context whole-branch review** and fix disposition; commit
  docs/evidence and review fixes with `git commit -s`.

## Acceptance and Test Coverage Matrix

| Requirement | Exact/high-signal tests | Negative proof |
|---|---|---|
| R1 binding+toolchain state isolation | system/pixi distinct prefix/home/cache; fingerprint mismatch detection | remove toolchain component -> state collision test red |
| R2 vcpkg root/cache safety | manifest install writes buildtrees/packages in workspace cache; managed tool root file set unchanged | remove `--x-buildtrees-root`/`--x-packages-root` -> tool root polluted |
| R3 Conan profile/home isolation | switch toolchain regenerates/invalidates generated profile; explicit profile preserved; locked/frozen mismatch matrix | drop profile toolchain context -> stale profile accepted |
| R4 mode semantics | default/locked/frozen state missing/stale/lock-mismatch/tool-missing matrix; locked failure preserves old | allow frozen rebuild/write or locked managed download -> test red |
| R5 materialization scope | target only materializes referenced deps; shared binding once; needs no env propagation; deps install no-arg all / id subset | restore all-deps loop -> unrelated failing dep blocks target |
| R6 TUI session switch | PTY/unit: activate sets env+toolchain, refresh, reset, exit restore, running disabled, config unchanged | drop toolchain override or reset -> test red |
| R7 docs/evidence/gates | derived docs updated; smoke extended; negative proofs; final gates | stale docs/markers gate red |

## Review Focus

1. **No stale artifact reuse:** switching or changing toolchain/fingerprint must
   never reuse mismatched prefix/home/profile; locked replacement is atomic and
   preserves old state on failure; frozen never writes/tools/network.
2. **Tool cache purity:** managed vcpkg root stays immutable; buildtrees/packages/
   downloads/binary cache live under workspace binding+toolchain state; no host
   ambient Conan/VCPKG leakage.
3. **Scope correctness:** execution materializes only active plan deps; shared
   bindings once; `deps install` no-arg all; no automatic needs env inference.
4. **TUI truthfulness:** active markers/details/doctor/child args all agree with
   effective flags; no config writes; running actions gated; reset matches startup
   default semantics; live provider logs/cancel remain intact.
5. **Compatibility:** config/lock schema and legacy configs unchanged; old local
   state not silently destroyed; diagnostics/goldens/docs synced.
