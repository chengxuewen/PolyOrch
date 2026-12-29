# Repeatable Install Lifecycle and Dependency Examples Consolidation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use `executing-plans` (inline) or
> `parallel-subagent-delivery` to implement this plan task-by-task after explicit
> user authorization. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **Status: implemented locally 2026-12-28** (merged plan; one real
> dependency-provider first/repeat install smoke item remains environment-blocked).
> Follow-up install/export adjudications X1-X4 were user-adjudicated 4/4 on
> 2026-12-28; Task X3 is **implemented and verified locally 2026-12-28**
> (default install prefixes, isolated bundle example, refreshed lock, tests,
> goldens, docs/evidence, and gates), while X1/X2/X4 remain design boundaries.
> X3 supersedes F3's default install-disabled posture for `examples/dependencies`.
> Part C Task X3 below records the completed implementation, test, golden, lock,
> evidence, acceptance, and gate requirements.
> This is the single plan for the D99 repeatable/overwrite install lifecycle and
> the earlier `dependencies-example` workspace consolidation (6/6 adjudicated
> 2026-12-25). D99 install policy was user-adjudicated 5/5 on 2026-12-28, and all
> five follow-up scope/sequencing/binding/confirmation/diagnostic items were
> user-adjudicated 5/5 on 2026-12-28; the F5 diagnostic code name was then
> corrected to `POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED` by a follow-up
> adjudication (A, 2026-12-28) to fit the existing `ADAPTER` diagnostic domain.
> Evidence and honest limits: [`../../governance/install-lifecycle-evidence.md`](../../governance/install-lifecycle-evidence.md).
> No push/public tag/release or remote CI claim is made by this plan.

**Goal:** Implement a safe repeatable/overwrite install lifecycle for
PolyOrch-managed install prefixes (CMake install and bundle install), while
retaining the dependency-provider example consolidation into one
`examples/dependencies/` workspace with clear provider-prefixed names, one
shared Pixi toolchain environment, retained vcpkg+Conan coexistence, and a
selector-capable real-tool smoke script.

**Architecture:** Two ordered parts:
1. **Install lifecycle (first):** a workspace-private local-state ownership
   ledger plus staging/validation/atomic replacement for PolyOrch-managed
   install prefixes; CMake install and bundle install share the core service;
   process `[install]` commands and JS actions bound to install remain explicitly
   outside managed replacement (they receive prefix env only; user command owns
   the destination). Owned/unchanged prefixes replace transactionally; absent/
   empty destinations install normally; unowned/modified non-empty destinations
   fail closed in non-interactive contexts and use explicit confirmation or
   `--replace` in interactive contexts. Process/JS custom install behavior and
   `clean` build-only semantics remain explicit boundaries.
2. **Dependency example consolidation (after lifecycle, or independently verified):**
   keep the existing single-workspace example model: one `polyorch.toml`
   declares both `[deps.*]` bindings and both targets over the provider source
   subdirectories `vcpkg/` and `conan/`. Rename the workspace, targets, CMake
   projects, native package names, and Pixi environment; preserve `system` and
   `pixi` toolchain switching on the shared `pixi.toml`/`pixi.lock`; extend
   `scripts/ci/test-deps-real.sh` with a provider selector while keeping the
   default full run. The renamed `vcpkg_smoke` / `conan_smoke` targets remain
   default install-disabled and are verified with explicit `--prefix` for
   repeat/overwrite install behavior.

**Spec:** This merged plan records the install-lifecycle D99 decisions plus the
earlier dependency-example consolidation decisions; no separate `DESIGN.md` is
needed for the layout/docs/script portions. All follow-up adjudications are now
closed (5/5); implementation still requires explicit user authorization.

## Install Lifecycle Decisions (D99, user-adjudicated one by one 5/5, 2026-12-28)

| # | Decision | Key note |
|---|---|---|
| D99-1 | **A** -- default repeat/overwrite policy | Destination previously installed by PolyOrch for the same target/action and matching its ownership ledger may be replaced transactionally: prepare/validate new packed tree in staging, atomically swap/replace prefix, remove stale files owned by previous install; failed/interrupted install leaves old prefix intact or recoverable; absent/empty destination installs normally; managed behavior replaces empty-only refusal |
| D99-2 | **A** -- ownership evidence | Workspace-private local-state ledger under PolyOrch local state (not delivery tree, not portable lock) records prefix identity, target/action owner, file list and content digests; owned only when path/owner/list/digests match; missing/extra/modified files make it unowned/modified; reuse D96 private-file confinement and journal/recovery; no hidden marker file inside install tree |
| D99-3 | **A + interactive confirmation** | Non-empty unowned/modified/mismatched destination: interactive human terminal shows destination and mismatch summary and asks explicit confirmation (`y`/`yes`; default No; N/Enter/EOF/Ctrl-C cancels without changes and exits non-zero); confirmation uses same replace path as explicit `--replace`; non-interactive (`--json`, non-TTY, `CI`, TUI worker child) never reads stdin and fails closed with hint to `--replace`; `--replace` bypasses prompt; full-screen TUI uses existing in-app confirmation modal, worker child cannot prompt on terminal |
| D99-4 | **A** -- install directory naming | Keep `dist/install/<target>` as documented workspace convention; `dist/` holds generated deliverables, `install/` is human-readable installed tree; `--prefix` remains CMake-aligned CLI/config term; do not use `out/` for install because pack already uses `out_dir`/`--out-dir` and `out/` is ambiguous/ephemeral |
| D99-5 | **A** -- `clean` and installed-tree lifecycle | `clean` remains build-tree cleanup only and never deletes installed prefix; repeat/overwrite is handled by managed transaction; removing installed tree requires explicit action; dedicated uninstall/removal command using ownership ledger is deferred as future feature |

## Install Lifecycle Follow-up Adjudications (2026-12-28, 5/5 user-adjudicated one by one)

| # | Decision | Key note |
|---|---|---|
| F1 | **A** -- managed install scope | CMake install and bundle install share the core lifecycle/ledger and transactional replace; process adapter `[install]` commands and JS actions bound to install are explicitly outside managed replacement (prefix env only; user command owns destination); future adapters reuse shared helper |
| F2 | **A** -- sequencing/test anchor | Implement install lifecycle first independent of the planned `examples/dependencies` rename; tests use tutorial cpp, bundle, and temp fixtures and do not hardcode old `examples/cpp-deps` names; this merged plan adds rename verification for `vcpkg_smoke`/`conan_smoke` with explicit `--prefix` first/repeat install |
| F3 | **A** -- dependency-example default install bindings | `examples/dependencies` `vcpkg_smoke`/`conan_smoke` remain default install-disabled; verify via explicit `--prefix`/config in tests; tutorial cpp remains default binding; matrix counts remain 49 execution + 23 capability + 7 failure after rename. **Superseded by X3 (2026-12-28):** after Task X3 lands, both targets have default `dist/install/<target>` prefixes and the matrix baseline becomes 51 execution + 21 capability + 7 failure. |
| F4 | **A** -- TUI confirmation mechanism | Read-only preflight via shared engine check before spawning worker; when confirmation is needed show existing TUI confirm modal; confirm passes `--replace` to worker, cancel starts no worker/produces no changes; worker final validation still handles preflight-to-run races (TUI thin frontend does not duplicate ledger rules) |
| F5 | **B** (code name corrected by follow-up A, 2026-12-28) -- diagnostics/help-code contract | Add one shared `POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED` code for CMake+bundle managed install foreign/modified/needs-confirm; detail carries `prefix`, `reason` (`foreign`/`modified`) and mismatch summary; help explains owned auto-replace, interactive confirm, non-interactive `--replace`/new prefix; retain `POLYORCH_ADAPTER_INSTALL_DEST_NONEMPTY`/`POLYORCH_ADAPTER_BUNDLE_DEST_NONEMPTY` for non-directory/legacy/bundle-pack cases with help updated to their narrowed meaning; update registry/samples/fixtures/coverage/schema-freeze/generated docs; keep schemas v1 area enum unchanged |

## Install/Export Follow-up Adjudications (2026-12-28, user-adjudicated one by one 4/4)

> **Status: decided, implementation pending explicit user authorization.** X3
> supersedes the F3 default install-disabled posture for `examples/dependencies`.

| # | Decision | Key note |
|---|---|---|
| X1 | **A** -- multi-target/workspace selection entry | Keep explicit static `[bundles.<id>]` members as the only multi-target selection mechanism; no CLI `--all`/multi-selector or implicit library-target discovery. "All workspace libraries" is expressed by an explicit bundle. |
| X2 | **A** -- exported content scope | Export the complete set produced by the target's native install rules; do not add PolyOrch component/tag filtering in v1. Library-only export uses a project-level pure-library target or a future separate ruling. |
| X3 | **C** -- `examples/dependencies` default posture | Add default install prefixes `dist/install/vcpkg_smoke` and `dist/install/conan_smoke` for both targets and add an explicit `isolated` bundle example for multi-target export; bundle install still requires explicit `--prefix`. Supersedes F3; Part C Task X3 below defines the required config/lock/tests/golden/docs/evidence/acceptance/gates. |
| X4 | **A** -- `dist` delivery | Keep directory-first managed install into `dist/install/...`; `pack` remains staging (not an archive); v1 adds no built-in tar/zip. Single-file archives use native tools/scripts (e.g. CPack/Meson/script) or a future separate ruling. |

### Adjudication detail and evidence

- X1: single target/bundle selector surface (`docs/derived/cli.md:30-37`), explicit bundle declaration (`docs/derived/cli.md:509-512`), bundle layout/install (`crates/polyorch-cli/src/run.rs:1300-1360`, `1694`), and no `--all`/multi-selector found in CLI/docs (grep 2026-12-28); community practice (CMake install prefix/components, Meson install/tags, Cargo workspace selection/install limitation) recorded in the walkthrough (live-web snippets 2026-12-28).
- X2: native install rules are authoritative; current example CMake projects install library + executable + headers/config/pc/license; no component/tag field exists in `schemas/polyorch.schema.json` target action bindings or CLI, and the CMake adapter has no component/tag pass-through (`crates/polyorch-adapters/src/cmake.rs:843-940`, `1066-1135`); community practice (CMake COMPONENT/--component, Meson --tags, Conan components) recorded in the walkthrough (live-web snippets 2026-12-28).
- X3: F3 historically said default install-disabled (F3 decision row above; before Task X3, `examples/dependencies/README.md:62-65`; tests `crates/polyorch-cli/tests/example_log_matrix.rs:1927`, `install_lifecycle.rs:824`; now superseded by X3); tutorial cpp has a default prefix (`examples/tutorial/polyorch.toml:55-56`). `vcpkg/LICENSE` and `conan/LICENSE` differ (`diff -q` non-zero 2026-12-28) and both install `share/licenses/LICENSE`, so the bundle example must use `isolated` layout or explicit member destinations, not a colliding merged layout. Community default-prefix practice (CMake/Meson/vcpkg) recorded in the walkthrough (live-web snippets 2026-12-28).
- X4: D99-4 keeps the `dist/install/<target>` convention (`docs/plans/install-lifecycle/PLAN.md:60`), managed install lifecycle/no uninstall-GC (`docs/derived/cli.md:44-63`), CMake pack staging/install and non-empty `--out-dir` fail-closed (`crates/polyorch-adapters/src/cmake.rs:843-940`, `1066-1135`), and no built-in archive/CPack path in the CMake adapter (grep 2026-12-28). Community practice (CPack archive generators, Meson dist source archive, vcpkg export formats) recorded in the walkthrough (live-web snippets 2026-12-28).
- Status: Task X3 is implemented and verified locally 2026-12-28 (config/lock/tests/goldens/docs/evidence/gates); X1/X2/X4 are design boundaries with no code change. Existing real-provider smoke limits remain as recorded in the evidence.

## Dependency Example Adjudication Results (user-adjudicated one by one 6/6, 2026-12-25)

| # | Decision | Key note |
|---|---|---|
| 1 | **C** -- provider-prefixed names | Targets `vcpkg_smoke` / `conan_smoke`; workspace/package/Pixi/CMake names aligned; no old `cpp_*` target names |
| 2 | **A** -- keep full shared Pixi env | One shared `pixi.toml`/`pixi.lock` at the workspace root; both `system` and `pixi` toolchain switches stay available |
| 3 | **B** -- keep combined coexistence showcase | Keep a real workspace that uses vcpkg and Conan together; the single workspace in Decision 4 satisfies this without a separate `combined/` copy |
| 4 | **A (revised)** -- single workspace `examples/dependencies/` | One `polyorch.toml`, one `polyorch.lock`, one Pixi env; `vcpkg/` and `conan/` remain source subdirectories; the multi-workspace split proposal is superseded |
| 5 | **C** -- selector-capable single smoke entrypoint | Keep `scripts/ci/test-deps-real.sh`; support `vcpkg` / `conan` / default `all`, with tool checks tightened to the selected provider |
| 6 | **C** -- preserve history with path notes | Live docs/scripts/`.gitignore` use the new path; affected historical plan/evidence files keep original commands plus a one-line English rename note |

### Decision 1 detail: provider-prefixed names

- Workspace name, native package names (`vcpkg.json`, `conanfile.py`), Pixi
  environment name: `dependencies-example`.
- Targets and CMake projects/executables: `vcpkg_smoke`, `conan_smoke`.
- Build output directories: `.polyorch/build/vcpkg_smoke/release/` and
  `.polyorch/build/conan_smoke/release/`.

### Decision 2 detail: one shared Pixi toolchain environment

- Keep `[env.system]` and `[env.pixi]` in the workspace's `polyorch.toml`; **default
  env/toolchain is `pixi`** (user correction 2026-12-28), with explicit
  `--env system --toolchain system` override retained.
- Keep one root `pixi.toml`/`pixi.lock` with CMake, Ninja, compilers, Conan, and
  existing helper packages; verify or regenerate the lock through Pixi, never by
  hand-editing it.
- Preserve default Pixi `--locked`/`--frozen`/`doctor` coverage and explicit system
  override coverage for both dependency bindings.

### Decision 3/4 detail: single workspace with coexistence

```text
examples/
  tutorial/
  dependencies/
    README.md
    polyorch.toml          # dependencies-example
    polyorch.lock
    pixi.toml
    pixi.lock
    vcpkg.json             # fmt via vcpkg
    vcpkg/
      CMakeLists.txt       # vcpkg_smoke
      CMakePresets.json
      main.cpp
    conanfile.py           # zlib via Conan
    conan.lock
    conan-profile
    conan/
      CMakeLists.txt       # conan_smoke
      CMakePresets.json
      main.c
    # future: xrepo/ and nuget/ content added in this same workspace
```

- Do not create `examples/dependencies/vcpkg/`, `conan/`, or `combined/` as
  separate PolyOrch workspaces. `vcpkg/` and `conan/` remain native source
  subdirectories of the one workspace.
- Future Xrepo/NuGet additions stay in this workspace; if a provider needs a
  different toolchain, add another `[env.*]` binding rather than splitting the
  workspace.

### Decision 5 detail: smoke selector

- `scripts/ci/test-deps-real.sh` with no arguments runs all supported providers
  (`all`).
- Accept `vcpkg`, `conan`, or `all`; reject unknown selectors with a clear usage
  failure.
- Check only the tools required by the selected provider(s), while keeping the
  shared `POLYORCH_BIN`, `pixi`, `cmake`, and `ninja` checks needed for the
  selected path.
- Keep the fresh temp-workspace copy and `.polyorch`/`.pixi` removal so developer
  local state is never reused. Future provider additions should follow the same
  selection/check pattern.

### Decision 6 detail: live vs historical paths

- Update live docs/scripts/indexes to `examples/dependencies/` and new names.
- Keep the original command/path text in historical plans and evidence; add one
  English rename note near the top of each affected historical file:
  `> Note: \`examples/cpp-deps\` was later renamed to \`examples/dependencies/\`; commands below preserve the original path.`

## Global Constraints

- Branch `next`; no push, public tag/release, or remote CI claim; all tracked
  artifacts English (C4); commit shape C9 if a commit is requested.
- No product config/lock schema changes and no new dependencies; native
  manifests/locks remain authoritative; no new `#[ignore]`.
- Install lifecycle: machine event schema/provenance/exit-code contracts remain
  intact; the ruled F5 diagnostic addition is the single shared
  `POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED` code with structured detail
  and updated registry/samples/fixtures/coverage/schema-freeze/generated docs;
  keep schemas v1 diagnostic area enum unchanged and update the old
  `POLYORCH_ADAPTER_INSTALL_DEST_NONEMPTY` help to its narrowed scope; ownership
  state is local-only (not portable lock); reuse D96 private-file confinement/
  journal recovery and integrate with doctor state checks; do not embed hidden
  markers in the installed tree; never auto-delete legacy state; keep `clean`
  build-only.
- All follow-up adjudications F1-F5 and the F5 code-name correction A are
  closed; implementation must follow the rulings above and must not weaken
  diagnostics/safe-fs/provenance contracts.
- One workspace, one `polyorch.toml`, one `polyorch.lock`, one shared Pixi
  environment; do not duplicate the workspace or add a third combined example.
- D96 local-state safety: never auto-delete legacy/unmarked `.polyorch` or `.pixi`
  state in the moved example; moving the directory changes workspace identity, so
  local ignored state must be moved aside or regenerated with user confirmation
  before real local runs. Verification may use fresh temp copies.
- Lockfiles are generated/verified by tools, never hand-edited:
  `polyorch.lock` regenerated for the renamed workspace/config; `pixi.lock`
  verified or regenerated after the Pixi name change.
- Live documentation and scripts must not retain stale `examples/cpp-deps`
  references; historical files must retain their original records plus the
  one-line rename note.
- Format only touched Rust files with `rustfmt --edition 2021`; never run
  workspace-wide `cargo fmt`. Do not hand-edit generated layers; sync via
  `python3 scripts/agents/agents-cli.py sync` and refresh context budget via
  `python3 scripts/context-budget-check.py --write` when required.

## File Structure

### Install Lifecycle (Part A)

- Core install lifecycle/ledger module under `crates/polyorch-core/` (private
  local-state schema/load/update, file list/digest checks, staging/swap/journal
  recovery; reuse `state_fs` safety and D96 patterns; candidate ledger path
  `.polyorch/state/installs/<prefix-key>.json`, exact schema decided in A1; must
  integrate with `doctor_state_checks`/`walk_markers` in
  `crates/polyorch-cli/src/main.rs`, state permission/symlink/usage checks, and
  local-state docs).
- CMake adapter install path (`crates/polyorch-adapters/src/cmake.rs`) and bundle
  install path (`crates/polyorch-cli/src/run.rs`): both use shared lifecycle
  helper instead of duplicated non-empty checks; preserve staging/validation and
  `dist/install/<target>` naming.
- CLI/help/flags (`crates/polyorch-cli/src/main.rs`): `--replace`, prompt/
  non-interactive gating, exit-code behavior, and F5 shared
  `POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED` diagnostic/help text;
  preserve the existing `--replace` passthrough for `fs copy/link`
  (`main.rs:156`, `main.rs:1730,1783`) and scope managed install parsing
  explicitly.
- TUI (`crates/polyorch-cli/src/tui_fullscreen.rs`, `tui_exec.rs`): F4 A
  read-only preflight + existing confirmation modal (confirm passes
  `--replace`; cancel no side effects); worker child remains `--json` and never
  reads terminal input.
- Tests/evidence: new lifecycle integration tests (e.g.
  `crates/polyorch-cli/tests/install_lifecycle.rs`), TUI PTY tests, CMake/bundle
  adapter tests, update existing `target_actions.rs`/`tui_exec.rs`/
  `d96_local_state.rs`/doctor tests/matrix as needed, new
  `docs/governance/install-lifecycle-evidence.md`; docs
  `docs/derived/cli.md`, `docs/derived/adapters.md`,
  `docs/derived/environment.md`, diagnostics registry/doc, tutorial/example
  docs, status/decisions/plan index.

### Dependency Examples Consolidation (Part B)

- Move/rename `examples/cpp-deps/` to `examples/dependencies/` (git history
  preserved with `git mv` where practical), then update:
  - `examples/dependencies/polyorch.toml` -- workspace name, target names,
    dependency bindings unchanged in meaning (`vcpkg` fmt, `conan` zlib).
  - `examples/dependencies/vcpkg.json` and `examples/dependencies/conanfile.py`
    -- package name `dependencies-example`.
  - `examples/dependencies/pixi.toml` -- environment name
    `dependencies-example`; verify/regenerate `pixi.lock`.
  - `examples/dependencies/vcpkg/{CMakeLists.txt,CMakePresets.json}` and
    `examples/dependencies/conan/{CMakeLists.txt,CMakePresets.json}` -- project,
    executable, and build directory names `vcpkg_smoke` / `conan_smoke`.
  - `examples/dependencies/README.md` -- update commands/names and keep D96
    legacy-state guidance; include a short note that the directory was formerly
    `examples/cpp-deps`.
  - `examples/dependencies/polyorch.lock` -- regenerate for new config; verify
    no host paths/local state leak into the portable lock.
- Create/update live index and scripts:
  - `examples/README.md` -- add a Dependencies section linking
    `examples/dependencies/README.md` and describing the single workspace.
  - `scripts/ci/README.md` -- update the optional real smoke description/path.
  - `scripts/ci/test-deps-real.sh` -- selector-capable single entrypoint; update
    paths, target names, artifact checks, and summary text.
  - `scripts/ci/test-examples-real.sh` -- update the live example selector
    (`cpp-deps` -> `dependencies`), copy path, tool checks, target names, and
    usage/self-test expectations.
  - `.gitignore` -- replace `/examples/cpp-deps/.polyorch/` with
    `/examples/dependencies/.polyorch/` (and verify `.pixi`/`polyorch.lock`
    ignore/commit behavior).
  - `docs/derived/adapters.md`, `docs/derived/environment.md`,
    `docs/derived/cli.md` -- update live references to the new example path,
    provider notes, log-contract selector/golden names (`tutorial/cpp-deps/root`
    and `tests/golden/log-contract/*`), and `test-examples-real.sh` usage.
  - `crates/polyorch-cli/tests/example_log_matrix.rs` and
    `tests/golden/log-contract/{cpp-deps.json,failures.json}` -- rename/update
    label, cell keys (`examples/dependencies`), targets (`vcpkg_smoke`/
    `conan_smoke`), and golden filenames/contents while preserving the
    49 execution + 23 capability + 7 failure coverage counts.
- Historical rename notes (keep original commands/paths, add one-line note):
  - `docs/governance/deps-provider-evidence.md`
  - `docs/governance/deps-toolchain-evidence.md`
  - `docs/governance/target-actions-evidence.md`
  - `docs/governance/logging-contract-evidence.md`
  - `docs/plans/deps-toolchain/DESIGN.md`
  - `docs/plans/deps-toolchain/PLAN.md`
  - `docs/plans/deps-toolchain-revision/PLAN.md`
  - `docs/plans/local-state-architecture/DESIGN.md`
  - `docs/plans/local-state-architecture/PLAN.md`
  - `docs/plans/target-actions/PLAN.md`
  - `docs/plans/logging-contract/PLAN.md`
- Plan bookkeeping: update `docs/plans/README.md` status table row for this plan
  and refresh `docs/governance/CONTEXT-BUDGET.md` through the budget writer if
  the docs gate requires it.

## Implementation Tasks

Execution order: all follow-up adjudications are closed (F1-F4 A, F5 B);
implement **Part A install lifecycle first** independent of renamed examples
(Decision F2), then carry out **Part B dependency example consolidation** and
its cross-check. Part A, Part B, and **Part C Task X3** (install/export
follow-up, X1-X4) are implemented and verified locally on 2026-12-28.

### Part A — Install Lifecycle

#### Task A1: Shared ownership ledger and transactional install core (CMake + bundle)

- [x] Decision gate: D99 5/5 + follow-up F1-F4 A + F5 B + F5 code-name correction A (2026-12-28); no pending adjudications remain.
- [x] Define local-state ledger schema under `.polyorch/state/installs/` (or
      approved equivalent) containing prefix identity, owner target/action,
      installed file list + content digests, generation/ownership identity;
      enforce private-file/confinement checks and recover/clean stale records
      safely per D96; never add hidden files to the installed tree or portable
      lock.
- [x] Integrate the ledger location with the D96 doctor/state contract: ensure
      `walk_markers`/state checks do not misclassify ledger JSON, update
      `state-usage`/`state-permissions`/`state-symlinks`/`state-legacy`
      expectations, and update local-state docs/tests (or move the ledger
      outside the marker tree with a documented private path).
- [x] Implement shared transactional replace service: absent/empty destination
      installs normally; owned+unchanged prefix prepared/validated in staging,
      then atomically swapped/replaced; stale previously-owned files removed;
      failure/interruption leaves old prefix intact or recoverable via journal;
      unowned/modified/extra/removed files detected and reported as replacement
      candidates, never silently overwritten.
- [x] Wire CMake install (`cmake.rs`) and bundle install (`run.rs`) through the
      shared service (both currently reject non-empty with separate checks);
      preserve CMake SDK validation, bundle layout/manifest generation, safe-fs
      symlink checks, workspace single-writer lock, existing outputs/provenance.
- [x] Define/document boundary for process `[install]` commands and JS actions
      bound to install: prefix env only, user command owns destination, not
      covered by managed ledger/atomic replace; future adapters reuse helper.
- [x] Keep `clean` build-only (never deletes installed prefix) and document no
      automatic uninstall/GC in this plan.

#### Task A2: Foreign/modified handling, CLI `--replace`, interactive prompt, TUI confirmation

- [x] Implement ruled F5 diagnostic/help/error contract: add shared
      `POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED` (ADAPTER area; detail
      `prefix` + `reason` (`foreign`/`modified`) + mismatch summary) for
      CMake/bundle install foreign/modified/needs-confirm; update old
      `POLYORCH_ADAPTER_INSTALL_DEST_NONEMPTY` help to its narrowed
      non-directory/legacy scope; retain
      `POLYORCH_ADAPTER_BUNDLE_DEST_NONEMPTY` for non-directory/bundle-pack
      cases; keep schemas v1 diagnostic area enum unchanged.
- [x] Synchronize generated diagnostic artifacts: update `schemas/diagnostics.json`,
      `tests/fixtures/diagnostics/sample-objects.json`,
      `tests/golden/diagnostic-coverage.json` (ADAPTER ownerTask `T1A-6`),
      `docs/governance/diagnostics-registry.md` via
      `python3 scripts/ci/check-diagnostics.py --write`, and
      `tests/golden/schema-freeze.json` via
      `python3 scripts/ci/check-schema-golden.py --write`; run both self-tests
      and checks; keep machine NDJSON schema/exit-code semantics explicit.
- [x] Implement `--replace` parsing/wiring without regressing existing
      `fs copy`/`fs link`: preserve the current `main.rs:156` passthrough and
      `main.rs:1730,1783` behavior, scope the managed install flag in CLI/help/
      usage, and ensure process/JS custom installs do not treat it as managed
      lifecycle; add regression tests for all three paths.
- [x] Implement TUI confirmation flow (F4 A: read-only preflight via shared
      engine check before spawning worker; existing confirm modal; confirm passes
      `--replace` to worker; cancel starts no worker/produces no changes; worker
      final validation handles preflight-to-run races; no terminal stdin prompt
      in worker child), preserving TUI usability on cancel/confirm/failure.
- [x] Implement direct CLI interactive confirmation where stdin/stdout is a
      human TTY and not `--json`/non-TTY/CI/plain-TUI worker: show destination
      path and mismatch/missing/extra summary, default No, explicit `y`/`yes`
      proceeds using the same replace path; N/Enter/EOF/Ctrl-C cancels with no
      changes and non-zero exit. Non-interactive contexts never read stdin and
      fail closed with `--replace` hint; `--replace` bypasses prompt in all
      contexts. `--replace` wired through CLI/help/script env; F5 diagnostic
      help/detail points users to the same path.

#### Task A3: Install lifecycle tests, negative proofs, and evidence

- [x] New lifecycle tests (e.g. `install_lifecycle.rs`) covering: owned prefix
      repeat install succeeds; changed content replaces and removes stale owned
      files; owned prefix with modified/extra/missing file classified correctly;
      foreign non-empty prefix refuses non-interactively without reading stdin
      (timeout assertion) and requires `--replace`; `--replace` succeeds;
      failure/interruption preserves/recoveres old prefix; ledger schema/
      permission/symlink/forged-marker checks; clean leaves installed tree;
      D96 doctor state checks (`state-usage`/`state-permissions`/`state-symlinks`/
      `state-legacy`) recognize the ledger path without misclassification.
- [x] Interactive/CLI/TUI tests: PTY y/yes/N/Enter/EOF/Ctrl-C; cancel leaves bytes
      unchanged and non-zero exit; `--json`/CI/non-TTY no hang; TUI confirmation
      modal confirm/cancel and worker boundary; bundle install repeat/overwrite/
      foreign/confirm policy; process/JS custom install boundary documented and
      tested; CMake temp fixture repeat/overwrite; tutorial cpp repeat;
      `--replace` coexistence with `fs copy`/`fs link` and scoped process/JS
      behavior; `vcpkg_smoke`/`conan_smoke` explicit `--prefix` verification
      added once Part B landing exists (or via stable temp fixture before then).
- [x] Add negative proofs (assign next available N-numbers in evidence): skip
      ledger digest/file checks, auto-overwrite foreign without confirmation,
      non-interactive prompt hang, delete old prefix on failure, stale files
      retained/not removed, clean deletes install tree, bundle fallback skipped,
      process/JS incorrectly reported as managed, ownership path/symlink bypass,
      emit legacy/ambiguous code instead of `POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED`
      for foreign/modified states, regress `fs copy/link --replace`.
- [x] Update/add docs & evidence (`docs/derived/cli.md`,
      `docs/derived/adapters.md`, diagnostics docs, tutorial README/sections,
      new `docs/governance/install-lifecycle-evidence.md`) and record honest
      limits (process/JS out-of-scope, future uninstall deferred, real tool
      blocked rows distinct from pass).

### Part B — Dependency Examples Consolidation

#### Task 1: Move and rename the example workspace

- [x] Move `examples/cpp-deps/` to `examples/dependencies/` preserving git
      history; keep `vcpkg/` and `conan/` as source subdirectories of the one
      workspace.
- [x] Rename workspace/package/Pixi environment to `dependencies-example` and
      targets/CMake projects/executables/build directories to `vcpkg_smoke` and
      `conan_smoke`.
- [x] Update all commands and explanatory text in `examples/dependencies/README.md`;
      add the former-path note.
- [x] Regenerate/verify `polyorch.lock` and `pixi.lock` with tooling; do not
      hand-edit lockfiles. Confirm the portable lock remains free of host paths
      and local-state digests.
- [x] Verify the example config parses and plans without reading old ignored
      local state (use a clean temp copy if local `.polyorch`/`.pixi` exist).

### Task 2: Make the real smoke script selector-capable

- [x] Update `scripts/ci/test-deps-real.sh` to accept `vcpkg`, `conan`, or `all`
      (default `all`); reject unknown selectors with a clear error.
- [x] Tighten tool checks to the selected provider(s) while keeping required
      shared tool checks; preserve fresh temp copy and removal of copied
      `.polyorch`/`.pixi`.
- [x] Update the script's paths, target names (`vcpkg_smoke`/`conan_smoke`),
      artifact/build checks, and summary output; keep `system`/`pixi`,
      `--locked`, `--frozen`, and `doctor` coverage for each selected provider.
- [x] Add/execute a lightweight script check (`bash -n` plus invalid-selector
      behavior) and run `vcpkg`/`conan`/`all` paths where host tools/network are
      available; record blocked network runs honestly if they occur.

### Task 3: Update live docs, index, and historical notes

- [x] Update `examples/README.md`, `scripts/ci/README.md`, `docs/derived/adapters.md`,
      `docs/derived/environment.md`, `docs/derived/cli.md`, `.gitignore`,
      `scripts/ci/test-examples-real.sh`, `crates/polyorch-cli/tests/example_log_matrix.rs`,
      and `tests/golden/log-contract/{cpp-deps.json,failures.json}` to the new
      path/names/selectors/targets/golden keys.
- [x] Add the one-line English rename note to the eleven historical plan/evidence
      files listed above without rewriting their original commands/paths.
- [x] Verify no live doc/script/code retains stale `examples/cpp-deps`, bare
      `cpp-deps` selectors/golden labels, or old target names `cpp_vcpkg`/
      `cpp_conan`; verify historical files retain their original commands plus
      the note.

### Task 4: Verification and evidence

- [x] Run document/governance checks (`python3 scripts/context-budget-check.py`,
      `python3 scripts/agents/agents-cli.py check`, `bash scripts/check.sh
      --strict`, and relevant doc-example/link/i18n gates); refresh generated
      context budget if needed.
- [x] Run `cargo test --workspace --locked` (and clippy if any Rust-adjacent
      fixture/doc changes require it) plus any workspace fixture/schema checks
      that inspect `examples/`.
- [x] Run the selector-capable smoke script for available providers; record
      exact commands/results and any network/tool limitations. Do not claim a
      blocked real network smoke as passed.
- [ ] Verify `examples/dependencies` `vcpkg_smoke` / `conan_smoke` remain
      default install-disabled (Decision F3, historical posture now superseded by
      X3 — see Part C Task X3) and, with explicit `--prefix` or
      config binding, pass first install + repeated/overwrite install using the
      Part A lifecycle; record in evidence. Update
      `crates/polyorch-cli/tests/example_log_matrix.rs` and
      `tests/golden/log-contract/{cpp-deps.json -> dependencies.json,failures.json}`
      keys/names for the rename while preserving 49 execution + 23 capability +
      7 failure cells; update `scripts/ci/test-examples-real.sh` selector/self-test;
      do not add default install prefix bindings without a new ruling (X3 is the
      new ruling; implement it in Part C Task X3). **Local status:**
      default-install-disabled and explicit `--prefix` describe/plan verification
      passed; real vcpkg/Conan first/repeat install is blocked by missing host
      tools/network (`ninja`/`conan`/`vcpkg`) and is not claimed.
- [x] Re-check `git status`/`git diff` and report remaining local ignored state
      cleanup needs (`examples/dependencies/.polyorch`, `.pixi`) for user
      confirmation; do not auto-delete legacy state.

## Part C — Install/Export Follow-up Implementation (X1-X4)

X1/X2/X4 are design boundaries with no code/config change. Task X3 is the only
implementation work and is complete locally as recorded below.

### Task X3: `examples/dependencies` default install prefixes and isolated bundle example

- [x] Decision gate: X1-X4 user-adjudicated 4/4 (2026-12-28); this task implements
      X3 only. Do not add CLI `--all`/multi-selector, implicit library-target
      discovery, PolyOrch component/tag filtering, or archive/CPack behavior in
      this task (X1/X2/X4 boundaries).
- [x] Update `examples/dependencies/polyorch.toml`:
  - add `[targets.vcpkg_smoke.actions.install] prefix = "dist/install/vcpkg_smoke"`
    and `[targets.conan_smoke.actions.install] prefix = "dist/install/conan_smoke"`;
  - add explicit `[bundles.dependencies] layout = "isolated"` with members
    `vcpkg_smoke` and `conan_smoke` (no merged layout: the two native `LICENSE`
    files differ and both install `share/licenses/LICENSE`);
  - keep default env/toolchain `pixi`, `[env.system]` override, and native
    install rules unchanged; bundle install continues to require explicit
    `--prefix` (for example `--prefix dist/install/dependencies`).
- [x] Regenerate `examples/dependencies/polyorch.lock` with tooling after the
      config change (default build/update path; never hand-edit); verify
      `inputDigests.config` and target graph digest changed, no host paths or
      local-state digests leaked, and the refreshed lock is accepted by
      `--locked`/`--frozen` paths. Add a hermetic lock-freshness assertion: in a
      temp copy of `examples/dependencies` (including the committed lock),
      `clean target:vcpkg_smoke --locked --json` and
      `clean target:conan_smoke --locked --json` exit 0 (clean validates the
      lock without provider/tool materialization); a deliberately stale lock
      must fail (record as negative proof N61).
- [x] Update live docs:
  - `examples/dependencies/README.md`: replace the default-disabled paragraph
    with default `dist/install/<target>` install commands (no `--prefix`),
    explicit `--prefix` override and confirmation/`--replace` behavior, and
    bundle commands (`pack bundle:dependencies`,
    `install bundle:dependencies --prefix dist/install/dependencies`); document
    the isolated layout and explicit bundle prefix requirement.
  - `examples/README.md`: update the Dependencies section if it needs the
    default install/bundle example commands.
  - `docs/governance/install-lifecycle-evidence.md`: replace stale F3
    default-disabled rows with X3 verification/limits (keep historical F3 notes
    marked superseded).
- [x] Update tests:
  - Rewrite/rename
    `crates/polyorch-cli/tests/install_lifecycle.rs::dependencies_example_install_default_disabled_and_explicit_prefix_plans`
    to assert both targets report `install.enabled = true`, default outputs are
    `dist/install/<target>`, `plan` without `--prefix` uses the configured
    prefix, explicit `--prefix` still overrides, and the locked plan freshness
    assertions above pass.
  - Update
    `crates/polyorch-cli/tests/example_log_matrix.rs::dependencies_example_all_actions_default_pixi_and_explicit_install_lifecycle`
    to assert default `install` enabled (no disabled reason), no-`--prefix`
    first/repeat install, modified/foreign refusal and `--replace` work with
    default `pixi`, explicit `--prefix` override still works, and the existing
    CMake/Conan SDK source guards remain.
  - Add hermetic public-example bundle test
    `dependencies_example_isolated_bundle_pack_install_lifecycle` in
    `example_log_matrix.rs` (using the existing fake-tool workspace helpers):
    config source guard for `[bundles.dependencies]`/isolated/members;
    `plan bundle:dependencies` and `bundle:dependencies#pack|install` succeed;
    `pack bundle:dependencies` succeeds; `install bundle:dependencies --prefix
    dist/install/dependencies --json` installs isolated `vcpkg_smoke/` and
    `conan_smoke/` trees with distinct `share/licenses/LICENSE` contents (no
    collision) and a bundle manifest listing both members and `layout=isolated`;
    repeat install works; modified/foreign prefix refuses and `--replace`
    restores; missing `--prefix` fails with
    `POLYORCH_ADAPTER_INSTALL_PREFIX_REQUIRED`; install ledger exists and doctor
    state checks remain clean.
  - Keep disabled capability coverage for `deploy`. After X3, the two install
    cells move from capability to execution; refresh
    `tests/golden/log-contract/dependencies.json` with
    `POLYORCH_UPDATE_LOG_GOLDENS=1 cargo test -p polyorch-cli --locked --test
    example_log_matrix`, then rerun without that env to prove no drift. Expected
    baseline: **51 execution + 21 capability + 7 failure** total (dependencies:
    14 execution + 2 capability; tutorial 32+16; root 5+3; failures 7), with
    `example_log_matrix` passing all tests (6 existing + the new bundle test).
- [x] Optional real-tool smoke update in `scripts/ci/test-deps-real.sh`:
  verify each selected target installs without `--prefix` into its configured
  default prefix; for selector `all`, also run `pack bundle:dependencies` and
  `install bundle:dependencies --prefix dist/install/dependencies` with isolated
  assertions. Keep `--locked`/`--frozen` and explicit system override coverage;
  single-provider selectors must not attempt the two-member bundle. If host
  tools/network are unavailable, record honest FAIL/BLOCKED, never PASS.
  **Local status:** script updated and syntax/selector checked; full
  `test-deps-real.sh` was not run as a single invocation on this host; real
  manual `pack`/default-prefix `install`/bundle `install` passed on existing
  materialized provider state and the full-script limitation is recorded.
- [x] Add negative proofs N61-N62 in
      `docs/governance/install-lifecycle-evidence.md`:
      - N61 (stale lock): plant a stale `inputDigests.config` in
        `examples/dependencies/polyorch.lock`, observe the lock-freshness test
        (`clean target:vcpkg_smoke --locked --json`) red, restore from
        untouched backup, and confirm green.
      - N62 (bundle layout): change `[bundles.dependencies]` to
        `layout = "merged"` in a temp copy, observe the public-example bundle
        test red on the differing `LICENSE` files, restore, and confirm green.
      Record exact red/green commands and outputs for both.
- [x] Update plan bookkeeping after implementation: check off Task X3 items,
      update this plan's top status and `docs/plans/README.md` status row if
      needed, update `.agents/memorys/decisions.md` D99 addendum 6 status/evidence
      after implementation, update `scripts/ci/README.md` if the real smoke
      changes, and refresh `docs/governance/CONTEXT-BUDGET.md` via the budget
      writer when stale. Preserve historical F3 entries with a superseded note
      rather than rewriting them.
- [x] Run acceptance gates (record exact results in evidence) — local results:
      `install_lifecycle` 8 passed, `example_log_matrix` 7 passed (51/21/7),
      workspace 795 passed, fmt/clippy/check.sh/agents/context gates green,
      fast+integration lanes PASS, real manual pack/install/bundle commands
      passed; full `test-deps-real.sh` blocked/not run as one invocation:
  - `cargo test -p polyorch-cli --locked --test install_lifecycle`
  - `cargo test -p polyorch-cli --locked --test example_log_matrix`
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`
  - `cargo test --workspace --locked`
  - `bash scripts/check.sh --strict`
  - `python3 scripts/context-budget-check.py` and
    `python3 scripts/agents/agents-cli.py check`
  - `bash scripts/ci/run-lane.sh fast` and
    `bash scripts/ci/run-lane.sh integration` (record other lanes if run)
  - `bash -n scripts/ci/test-deps-real.sh` and selector checks if the smoke
    script changes; run optional real smoke only where tools/network permit,
    recording blocked rows honestly.
- [x] Acceptance criteria (all required):
  - both targets report `install.enabled = true` with default prefixes
    `dist/install/vcpkg_smoke` / `dist/install/conan_smoke`;
  - no-`--prefix` install succeeds twice transactionally into the configured
    prefix; modified/foreign prefixes still require confirmation or `--replace`;
    explicit `--prefix` still overrides;
  - `bundle:dependencies` uses isolated layout, packs/installs both members
    without `LICENSE` collision, and missing `--prefix` fails clearly;
  - refreshed `polyorch.lock` passes hermetic `clean ... --locked` checks and
    real `--locked`/`--frozen` paths where available, with no host-path leak;
  - log golden has 51 execution + 21 capability + 7 failure cells and no drift;
    docs/evidence/README no longer claim default-disabled;
  - all listed gates pass, with any real-tool blocked rows recorded honestly.

## Verification Matrix

| Check | Command | Pass criterion |
|---|---|---|
| Script syntax | `bash -n scripts/ci/test-deps-real.sh && bash -n scripts/ci/test-examples-real.sh` | rc=0 |
| Invalid selector | `scripts/ci/test-deps-real.sh bogus` | non-zero with usage error (no workspace mutation) |
| Workspace tests | `cargo test --workspace --locked` | rc=0 |
| Governance/check gates | `bash scripts/check.sh --strict` | all expected legs pass |
| Context budget | `python3 scripts/context-budget-check.py` | rc=0 |
| Generated layers | `python3 scripts/agents/agents-cli.py check` | rc=0 |
| Real smoke (optional) | `scripts/ci/test-deps-real.sh [vcpkg\|conan\|all]`; `bash scripts/ci/test-examples-real.sh --self-test` | selected provider(s) pass; unavailable tools/network recorded honestly; self-test passes |
| Diagnostics/schema goldens | `python3 scripts/ci/check-diagnostics.py --self-test && python3 scripts/ci/check-diagnostics.py`; `python3 scripts/ci/check-schema-golden.py --self-test && python3 scripts/ci/check-schema-golden.py` | rc=0; new ADAPTER code, sample, coverage (`T1A-6`), generated docs, and schema-freeze fresh; old non-empty help updated |
| Stale live path | `rg -n -e examples/cpp-deps -e cpp_vcpkg -e cpp_conan -e tutorial/cpp-deps --glob '!docs/plans/**' --glob '!docs/governance/**' --glob '!.agents/**' --glob '!examples/dependencies/README.md' --glob '!target/**' --glob '!.pixi/**' --glob '!.polyorch/**' --glob '!.git/**'; grep -qF 'formerly' examples/dependencies/README.md` | no stale live references (works on tracked/untracked files) and the intended former-path note remains |
| Historical rename notes | `for f in docs/governance/deps-provider-evidence.md docs/governance/deps-toolchain-evidence.md docs/governance/target-actions-evidence.md docs/governance/logging-contract-evidence.md docs/plans/deps-toolchain/DESIGN.md docs/plans/deps-toolchain/PLAN.md docs/plans/deps-toolchain-revision/PLAN.md docs/plans/local-state-architecture/DESIGN.md docs/plans/local-state-architecture/PLAN.md docs/plans/target-actions/PLAN.md docs/plans/logging-contract/PLAN.md; do grep -qF 'was later renamed to' "$f" || grep -qF 'examples/dependencies' "$f" || exit 1; done` | all eleven files updated without rewriting original commands/paths |
| Install lifecycle tests | `cargo test -p polyorch-cli --locked --test install_lifecycle`; existing adapter/TUI/PTY/example matrix suites | rc=0; owned repeat/stale cleanup/foreign/modified/interactive/non-interactive/rollback/bundle/process-JS boundary/clean/fs-copy-link-replace/doctor-state assertions pass with negative proofs recorded |
| Core/workspace gates after lifecycle | `cargo fmt --all -- --check` (check-only; format only touched files with `rustfmt --edition 2021`); `cargo clippy --workspace --all-targets --locked -- -D warnings`; `cargo test --workspace --locked`; `bash scripts/check.sh --strict`; six `scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}` lanes | all rc=0; evidence updated with exact counts/timings and honest blocked rows |
| X3 default install prefix + lock | `cargo test -p polyorch-cli --locked --test install_lifecycle dependencies_example_install` | both targets default `install.enabled = true`; plan without `--prefix` outputs `dist/install/<target>`; explicit `--prefix` override works; hermetic `clean ... --locked` accepts refreshed `polyorch.lock`; stale-lock negative proof N61 and merged-bundle collision proof N62 red |
| X3 isolated bundle example | `cargo test -p polyorch-cli --locked --test example_log_matrix dependencies_example_isolated_bundle` | `bundle:dependencies` config/plan/pack/install passes with isolated member trees, distinct `LICENSE`, bundle manifest, repeat/modified/foreign/`--replace`, missing-prefix refusal, ledger/doctor state |
| X3 log matrix/golden baseline | `cargo test -p polyorch-cli --locked --test example_log_matrix` (refresh once with `POLYORCH_UPDATE_LOG_GOLDENS=1`, then rerun without it) | no drift; 51 execution + 21 capability + 7 failure cells; two install cells execution; deploy cells still truthful disabled capability |
| X3 docs/evidence/negative proof | `rg` for stale default-disabled claims in `examples/dependencies/README.md`/`docs/governance/install-lifecycle-evidence.md`; check N61 row; `python3 scripts/context-budget-check.py`; `bash scripts/check.sh --strict` | docs updated with superseded note; N61-N62 red/green recorded; budget and strict gates pass |
| X3 optional real smoke | `bash -n scripts/ci/test-deps-real.sh`; `scripts/ci/test-deps-real.sh [vcpkg\|conan\|all]` | syntax rc=0; where tools/network exist, default-prefix install and `all` bundle pass; otherwise honest BLOCKED/FAIL recorded, never PASS |
| Merged plan acceptance | All D99/F/X adjudications and F5 code-name correction A closed; Part A evidence/diagnostic contract written; Part B rename/matrix/smoke verification passes; Part C Task X3 acceptance criteria pass; no old `examples/cpp-deps` live refs | single merged plan executed in order; no omitted target/path/diagnostic/test; X3 tests/golden/lock/docs/gates complete |

## Deferred / Open Items

- Actual implementation requires explicit user authorization after this plan
  review.
- Follow-up adjudications F1-F5, the F5 code-name correction A, and X1-X4 are
  closed (2026-12-28): CMake+bundle managed scope, sequencing,
  dependency-example bindings, TUI preflight confirmation, shared F5 diagnostic
  `POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED`, and install/export follow-up
  boundaries. There are no unresolved design adjudications in this plan; Part C
  Task X3 is implemented and verified locally.
- Process adapter `[install]` commands and JS actions bound to install are
  explicitly out of managed transactional scope (prefix env only; user command
  owns destination) and must be documented/tested as boundary; bundle install is
  in scope.
- `examples/dependencies` `vcpkg_smoke` / `conan_smoke` default install-disabled
  posture (F3) is superseded by X3 (2026-12-28): default `dist/install/<target>`
  prefixes and the explicit isolated `bundle:dependencies` example are implemented
  and verified locally; explicit `--prefix` still overrides the configured prefix.
- Future explicit uninstall/GC based on the ownership ledger is deferred; `clean`
  remains build-only. No default install directory rename from
  `dist/install/<target>` to `out/`.
- Local ignored legacy states under the moved example (`examples/dependencies/.polyorch`,
  `examples/dependencies/.pixi`) require user-confirmed move/cleanup or
  regeneration before local real runs; D96 refuses unrecognized legacy state.
- Real network/tool smoke may remain environment-limited (for example vcpkg
  patchelf download); any limitation is recorded rather than silently retried or
  marked passed.
- Future Xrepo/NuGet example content is out of this plan's scope and will follow
  the single-workspace structure; if a provider needs another toolchain, add an
  `[env.*]` binding in the same workspace.
