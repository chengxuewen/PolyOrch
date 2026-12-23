# D82 Toolchain, Environment, and Package Manager Integration Plan

> **Status: implemented locally 2026-12-23 (Tasks 1-6; 10/10 rulings plus A1/A2
> real-build gate approval); evidence and reviews recorded in
> `docs/governance/d82-toolchain-evidence.md`; no push/public release/remote CI claim.**
> Implementation was explicitly approved and Tasks 1-6 landed locally on 2026-12-23.
>
> **For agentic workers:** REQUIRED SUB-SKILL: use `executing-plans` (inline) or
> `parallel-subagent-delivery` task by task; each task starts with failing tests and
> ends with fmt/clippy/targeted tests and a DCO commit on branch `next`.

**Goal:** Make PolyOrch's environment, compiler, and package-manager story coherent across
the repository self-host target, the public tutorial workspace, release artifacts, and the
TUI: a bundled `pixi` provisions self-contained tool environments for C/C++/CMake,
Rust/Cargo, C#/dotnet, Python/uv, and JS/TS while PolyOrch remains a thin orchestrator
over native tools.

**Architecture:** Keep PolyOrch as the orchestrator; native tools and manifests remain
authoritative. Bundled `pixi` is the pinned environment manager binary; project
`pixi.toml`/`pixi.lock` remain the environment source of truth; providers return explicit
clean env deltas including pixi/conda activation variables; a global `--env` override
chooses a declared `[env.*]` binding without mutating static TOML; adapters invoke native
tools from the selected environment; Node gains an explicit `package_manager` selector;
TUI displays resolved bindings and read-only doctor status.

**Tech stack:** Rust 2021 workspace, existing provider/adapter boundary, embedded
official Bellard QuickJS `2026-06-04`, `ratatui 0.29`/`crossterm 0.28.1`, Linux x64
first.

**Spec:** this plan, `.agents/memorys/decisions.md` D82, `docs/derived/environment.md`,
`docs/derived/adapters.md`, `docs/derived/cli.md`, `docs/architecture.md`,
`docs/tutorials.md`.

## Adjudication Summary (user-adjudicated one by one, 2026-12-23)

| # | Decision | Ruling | Key note |
|---|---|---|---|
| 1 | TUI environment/toolchain/package-manager display scope | **B** | Workspace Outline adds selectable/filterable `Environments`, `Dependencies`, and `Execution` nodes; target/task Details also show resolved `env/exec/deps` plus doctor-derived tool hints; read-only queries only, no new tab. |
| 2 | How env provider variables reach native target builds | **A** | Target adapters use the selected provider's clean environment delta exactly like tasks: PATH is the provider environment only; missing tools fail instead of silently using host tools; `system` remains the explicit host fallback. |
| 3 | Default environment for `examples/tutorial` | **A** | Default tutorial switches to `pixi` with committed `pixi.toml` + `pixi.lock`; all six tutorial targets share the self-contained environment. |
| 4 | Default environment for the repository self-host target | **A** | Root `polyorch.toml` also defaults to a pixi environment for `target:self`; `bootstrap.sh` remains the contributor entry point. |
| 5 | Release distribution and bundled pixi | **A** | Official release packages include a pinned `pixi` executable by default; do not bundle `pixi-unpack` or pre-packed environments; fully offline prepared environments stay deferred. |
| 6 | Python and pip support | **A** | Python adapter stays on `uv` + `uv.lock`; PyPI/pip-style packages use pixi `pypi-dependencies`; no `provider = "pip"` and no plain `requirements.txt` adapter mode. |
| 7 | Tool provisioning and download timing | **A** | Bundled `pixi` provisions project tools on demand from committed `pixi.toml`/`pixi.lock` into pixi's shared cache/project env; do not bundle all tools; managed store stays pixi/uv explicit only; `plan`/`--dry-run`/`--frozen` remain read-only/no-download. |
| 8 | Compiler/toolchain configuration and switching | **B** | Declare multiple static `[env.*]` bindings; add global `--env <binding-id>` run override; selected binding drives active provider materialization/frozen checks/provenance and TUI display; no per-target compiler/raw-flag fields; pixi/conda activation variables propagate into the clean target env. |
| 9 | Package-manager selection per ecosystem | **B** | Keep adapter defaults; add explicit typed `package_manager` selection to the Node adapter (`pnpm` default, `npm`, `yarn`) with per-manager lock validation/commands/fixtures; Python stays `uv`, Rust `cargo`, C# `dotnet/NuGet`, other adapters unchanged; no lockfile auto-detection. |
| 10 | Cache, offline, and switching semantics | **A** | Keep `default`/`--locked`/`--frozen` tiers: default/`--locked` may materialize/download missing pixi packages on real execution; `plan`/`--dry-run` are read-only; `--frozen` verifies/uses only an already-prepared environment with no network/install/writes; `polyorch env install` prewarms; use pixi's standard shared cache and `.pixi/envs`; no new `--offline` flag and no pre-packed environment bundles now. |

No adjudication was skipped. Rejected alternatives are recorded in D82.

## Global Constraints

- Work on branch `next`; no push, public release, or remote CI claim; commits DCO-signed and
  C9-shaped. Repository artifacts stay English (C4); chat Chinese.
- Preserve closed static TOML, typed selectors, single-provider bindings, and explicit
  typed `needs`; no fallback list, no raw compiler flags in `polyorch.toml`, no second
  package lock, no lockfile auto-detection, and no implicit host fallback.
- `--env <id>` is the only new global selector. It must exist in `config.env`; unknown ids
  and use with `env install` positional ids are usage errors (exit 2). `--env` overrides
  target `env`, task `env_binding`, and `[defaults] env` for the invocation; without
  `--env`, existing resolution is unchanged.
- `plan`/`--dry-run` never download, install, or write `.polyorch`, `polyorch.lock`, or any
  `pixi.lock`; `--frozen` never invokes materialization/network writes; default/`--locked`
  may materialize only active environment bindings (not every declared binding).
- Target and task child environments are clean: `PATH` is the selected provider prefix/bin
  (never host `PATH` appended); pixi/conda activation variables and dependency-provider
  env are merged deterministically into the same clean map. `system` env uses host `PATH`.
- Keep TUI thin: reuse `query_data`/`doctor` and existing execution engine; no TUI-side
  installs/mutation, no new modal/tab, no duplicate scheduler/redaction.
- Keep `bootstrap.sh` unchanged as the D65 contributor entry point; repository pixi config
  does not force contributors to install pixi.
- Bundled pixi is the only bundled tool binary; `pixi-unpack`, uv, compilers, CMake, Node,
  rust, python, and dotnet stay unbundled and provisioned through project environments.
- No new `#[ignore]` tests; no weakening existing gates; all new checks need a negative
  proof (plant a single defect, observe red, restore green).
- Keep `status.md < 8000 B`, `AGENTS.md <= 16384 B`, and instructions <= 64 KiB; edit only
  handwritten source text and re-sync generated regions.

## Review Focus

1. `--env` must not silently mutate lock identity or materialize unused alternate
   environments, and `--env pixi --frozen` must work when another declared binding is
   `system`; conversely, explicitly selecting `system` under `--frozen` must still fail.
2. Activation-script variables (for example conda-forge `CXX`/`CMAKE_ARGS`) must reach the
   clean target environment without reintroducing host `PATH`, leaking ambient secrets, or
   writing/upgrading `pixi.lock` during probe/verify.
3. Node `package_manager` must reject mismatched/malformed lock files and preserve
   `--locked`/`--frozen` digest semantics for pnpm, npm, and yarn without auto-detecting
   the manager from lockfile presence.
4. Bundled pixi must resolve deterministically beside `polyorch`, stay covered by release
   checksum/attestation/license checks, and keep `release-smoke.sh`/old-glibc claims honest
   in a minimal rootfs without host Python/Node/Rust/C.
5. TUI config nodes must remain read-only (no build/test/clean/palette actions), preserve
   selection/filter/collapse/follow state through refresh, and never call subprocess
   version probes or write workspace state.

## File Structure

- Create: `crates/polyorch-cli/src/env_select.rs` — `--env` validation, target/task env
  binding resolution with override, active env id collection from plans.
- Modify: `crates/polyorch-cli/src/main.rs` — `Flags.env`, flag help/intent parsing, doctor
  env/path and compiler checks, additive `list`/`describe` fields, `env install`/TUI
  wiring.
- Modify: `crates/polyorch-cli/src/lockfile.rs` — active env provider filtering in
  `process_providers`/`validate_providers_readonly`, provider status results,
  activation env from provider outcomes.
- Modify: `crates/polyorch-cli/src/run.rs` — pass selected env binding/provider env into
  task and target execution; clean env merge; active env ids; child `tui_exec` flag
  forwarding.
- Modify: `crates/polyorch-cli/src/tui_exec.rs` — forward `--env` to execution children,
  never forward `--plain`/`--no-mouse`/`--no-color`.
- Modify: `crates/polyorch-lock/src/mode.rs` — frozen env-provider verification scoped to
  active env selections recorded in `ProviderStatus`; update lock tests.
- Modify: `crates/polyorch-providers/src/pixi.rs` — activation env retrieval from
  `pixi shell-hook --json`, no-mutation proof, activation env merge, program resolution.
- Modify: `crates/polyorch-providers/src/conda.rs` — capture conda activation env for
  materialize/verify paths; tests.
- Modify: `crates/polyorch-config/src/lib.rs` — optional `Target.package_manager` field
  and validation for Node only (`pnpm`/`npm`/`yarn`).
- Modify: `schemas/polyorch.schema.json` — additive `package_manager` property.
- Modify: `crates/polyorch-adapters/src/language.rs` — Node package-manager selector,
  lock validation and command/artifact mapping for `pnpm`/`npm`/`yarn`; tests.
- Create: `tests/fixtures/languages/node-npm/` and `tests/fixtures/languages/node-yarn/`
  with `package.json`, native lock files, and workspace member manifest.
- Create: `pixi.toml`, `pixi.lock` (root); `examples/tutorial/pixi.toml`,
  `examples/tutorial/pixi.lock`; modify `polyorch.toml`,
  `examples/tutorial/polyorch.toml`, `examples/tutorial/cpp/CMakePresets.json`.
- Modify: `scripts/ci/pins.json`, `scripts/release/build-release.sh`,
  `scripts/ci/check-release-metadata.py`, `scripts/ci/release-smoke.sh`,
  `scripts/ci/old-glibc-smoke.sh`, `scripts/ci/test-release.sh`,
  `scripts/ci/dependency_license_manifest.py`, `THIRD_PARTY_NOTICES`.
- Modify: `.github/workflows/release.yml` only if the build-release interface requires it.
- Modify: `scripts/check-tree-hygiene.py` (allow root `pixi.toml`/`pixi.lock`),
  `.gitignore` (allow committing `examples/tutorial/pixi.lock`), and
  `scripts/ci/validate-workspace-fixtures.py` (root env assertion becomes pixi; update its
  self-test/fixture).
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs`,
  `crates/polyorch-cli/tests/tui_exec.rs`, `crates/polyorch-cli/tests/tui_view.rs`,
  `crates/polyorch-cli/src/tui.rs` — config nodes, details, doctor integration, help,
  docs markers.
- Modify: `crates/polyorch-cli/tests/d78_examples.rs`,
  `crates/polyorch-cli/tests/d78_selfhost.rs`, `crates/polyorch-cli/tests/t1b4_contract.rs`,
  `crates/polyorch-cli/tests/g1a_review.rs`, and fake pixi shims in existing tests.
- Create: `docs/governance/d82-toolchain-evidence.md` (acceptance evidence and planted
  negative proofs); modify `docs/derived/environment.md`, `docs/derived/adapters.md`,
  `docs/derived/cli.md`, `docs/tutorials.md`, `docs/architecture.md`,
  `README.md`, `README_zh.md`, `examples/tutorial/README.md`, `examples/README.md`,
  `docs/plans/README.md`, `.agents/memorys/status.md`, `.agents/memorys/decisions.md`
  (D82 addendum).

---

### Task 1: `--env` override, clean target env, activation propagation

**Files:**
- Create: `crates/polyorch-cli/src/env_select.rs`
- Modify: `crates/polyorch-cli/src/main.rs`, `crates/polyorch-cli/src/run.rs`,
  `crates/polyorch-cli/src/lockfile.rs`, `crates/polyorch-cli/src/tui_exec.rs`
- Modify: `crates/polyorch-providers/src/pixi.rs`,
  `crates/polyorch-providers/src/conda.rs`
- Modify: `crates/polyorch-lock/src/mode.rs`
- Modify: `schemas/provenance.schema.json`, `schemas/events.schema.json` (additive
  `envBindings`), `tests/golden/contract-freeze.json` + generated
  `docs/governance/contract-freeze.md` (`--env` flag row), provenance/event golden tests.
- Test: `crates/polyorch-cli/tests/g1a_review.rs`, `t1b4_contract.rs`, new
  `crates/polyorch-cli/tests/d82_env.rs`, provider unit tests.

**Interfaces:**
- `Flags { env: Option<String> }`; `--env` is a value flag in `parse_flags` and
  `query_command_intent`.
- `env_select::validate_env_override(&Config, Option<&str>) -> Result<Option<String>, PolyError>`
  returns `POLYORCH_USAGE_INVALID_ARGUMENT` for unknown ids.
- `env_select::resolve_target_env(&Config, &Target, Option<&str>) -> Result<String, PolyError>`
  and `resolve_task_env(&Config, &Task, Option<&str>) -> Result<String, PolyError>` apply
  `--env` first, else existing config resolution.
- `env_select::active_env_ids(&Config, &Plan, Option<&str>) -> Result<BTreeSet<String>, PolyError>`
  collects resolved env ids for active target/task nodes; with `--env` returns that single
  id after validation.
- `probe_readonly` never invokes `pixi`/`conda`, never writes files, and keeps static
  contributions only (`PATH`, `PIXI_ENVIRONMENT_NAME`, `CONDA_PREFIX`,
  `CONDA_DEFAULT_ENV`).
- **Frozen no-tool contract preserved:** `verify_locked` MUST NOT invoke `pixi`/`conda`
  or write files under any mode (existing `vertical.rs`/`g1a_review.rs`/`t2a2_deps.rs`
  trace assertions must remain green). Activation environment is captured only for
  default/`--locked` materialization and stored in a private workspace-local cache under
  `.polyorch/env-activation/<provider>-<manifest+lock+env digest>.json` (0700 dir/0600
  file; schemaVersion, provider, manifest, lockfile, environment, manifestDigest,
  lockDigest, environmentVariables). `verify_locked` reads a matching cache if present
  and merges its activation vars; if the cache is absent it uses the provider static
  delta (so pre-D82 materialized fixtures keep working with no tool invocation); if the
  cache exists but is corrupt or digest-mismatched it fails with the provider verify
  error (`POLYORCH_PROVIDER_PIXI_VERIFY_FAILED` / `..._CONDA_VERIFY_FAILED`) and hint.
  No network, install, tool invocation, or writes happen in frozen.
- Pixi activation retrieval (materialize path only): run `pixi install --locked ...`
  then `pixi shell-hook --locked --manifest-path <manifest> --environment <env> --json`
  with clean `command_env` and a bounded timeout; snapshot manifest/lock bytes
  before/after and fail with existing provider lock error if changed. Parse JSON object
  requiring `environment_variables` (object of string values) and `activation_scripts`
  (array; validate shape, never execute scripts); reject invalid names/NUL; drop `PATH`,
  `PIXI_EXE`, `PIXI_IN_SHELL`, `PIXI_PROMPT`, `PIXI_PROJECT_*`,
  `PIXI_ENVIRONMENT_PLATFORMS`; keep `PIXI_ENVIRONMENT_NAME`, `CONDA_*`, compiler/flags
  variables (`CC`, `CXX`, `AR`, `AS`, `LD`, `NM`, `OBJCOPY`, `OBJDUMP`, `RANLIB`, `STRIP`,
  `CFLAGS`, `CXXFLAGS`, `CPPFLAGS`, `LDFLAGS`, `CMAKE_ARGS`, `CMAKE_PREFIX_PATH`,
  `PKG_CONFIG_PATH`, `SDKROOT`). Always keep `PATH=<workspace>/.pixi/envs/<env>/bin`.
- Conda activation (materialize path only): after `conda env create`/materialization,
  run `conda run --prefix <absolute-prefix> --no-capture-output /usr/bin/env -0` in
  clean env with bounded timeout; parse NUL-separated `KEY=VALUE`, keep the same safe
  activation key set, set `PATH=<prefix>/bin`, reject manifest/lock mutation, write the
  same activation cache format. `verify_locked` never invokes `conda`; fake pixi/conda
  shims updated to handle `--locked` `shell-hook --json`/`conda run` and emit trace.
- Target execution: `execute_target_adapter` receives `provider_results` and resolved env
  id; base env = selected env provider delta, then deps provider delta, then explicit
  `extra_env` (jobs); never append host `PATH`. Task `build_task_env` uses the same
  override and merge order.
- Ambient-env rule: adapters' `command_env` may inject only host `HOME` and `TMPDIR`
  when absent; host `PATH`, `CARGO_HOME`, and `RUSTUP_HOME` are not injected for a
  non-system provider. `system` provider contributes host `PATH`/`CARGO_HOME`/
  `RUSTUP_HOME` when present. Programs must resolve against the clean env `PATH` (shared
  helper used by cmake/cargo/language/process adapters), not parent-process `PATH`; test
  host PATH without tool + provider prefix with fake tool.
- `process_providers` must replace its `env_delta` with the contributions returned by the
  `materialize_locked`/`verify_locked` outcome (so activation variables from that step
  reach the child); `probe_readonly` contributions remain metadata/identity only.
- Frozen with missing activation cache: prefix exists and helper absent -> static delta
  used, no invocation, success (matches existing trace contracts); no helper binary is
  required under `--frozen`. `--locked` materialization creates/refreshes the cache.
- Active provider processing: `run::execute` computes active ids from plan+override and
  calls `process_providers(..., Some(&active_ids))`; `validate_providers_readonly` accepts
  active env ids and rejects `system` under `--frozen` only when selected/active; lock
  still records all declared env providers (so `expected_lock` projection stays
  independent of `--env`); `ProviderStatus` selections include only processed env
  results; `polyorch-lock` filters BOTH `check_frozen_providers` and
  `check_frozen_environments` env entries to providers named in `status.selections`
  (deps/exec checks unchanged); update `expected_lock`/`cmd_env_install` call sites to
  thread the active env ids/override, and add mixed-env lock tests.
- `env install`: `--env X` with no positional ids installs only `X`; `--env X env install Y`
  is usage error exit 2; without `--env` unchanged (all envs).
- `validate_env_override` runs for every config-loading command path (list/graph/describe/
  plan/doctor/env show/build/test/pack/run/clean/tui/fs/etc.) so unknown `--env` never
  slips through queries; `env show <target>` uses override, `env show <env-id>` with a
  differing `--env` is usage error exit 2, matching id ok.
- Provenance/status recording: add optional `envBindings: Vec<String>` (sorted active
  env ids resolved for this invocation) to provenance `run` schema/record and to
  `runStarted` event fields; lockfile identity/content remains independent of `--env`
  (all declared env providers remain in the portable lock) and a D82 addendum clarifies
  this. Update provenance/event schemas/goldens and tests.
- `tui_exec::child_args` forwards `--env <id>` when set and never forwards
  `--plain`/`--no-mouse`/`--no-color`.

- [ ] **Step 1: Write failing unit/integration tests.**
  - `env_select` tests: known id returns override; unknown id error on every config-
    loading query/exec path; target/task override beats explicit binding and defaults;
    `env show` override/conflict rules; `active_env_ids` collects target+task envs and
    rejects cycles/unknown via existing config validation; provenance/runStarted carry
    `envBindings`; pip provider and requirements-only python target reject explicitly.
  - Provider tests: fake pixi `install` + `shell-hook --json` returns
    `{"environment_variables":{"CC":"my-cc","CXX":"my-cxx","CMAKE_ARGS":"-DFOO=1","PATH":"/host/bin","PIXI_EXE":"/x","SECRET_HOST":"no"}}`;
    assert delta keeps `CC`/`CXX`/`CMAKE_ARGS`, `PATH` is prefix/bin only, host/PIXI keys
    dropped; `shell-hook --locked` receives trace entry; lock/manifest mutation by fake
    shell-hook fails; probe_readonly does not call shell-hook (trace file assertion);
    frozen verify uses matching activation cache without shell-hook/install/network trace
    and uses static delta when cache is absent.
  - Clean env test: workspace with two env bindings `gcc`/`clang`; `build target:x --env
    clang` materializes only clang (fake pixi trace), task env sees only clang PATH/CC,
    target adapter sees only clang PATH/CC, missing tool fails without host PATH fallback.
  - `--env pixi --frozen` with an unused declared `system` binding succeeds when pixi
    prefix exists; `--env system --frozen` fails `POLYORCH_FROZEN_PROVIDER_NOT_VERIFIABLE`;
    `--env unknown` fails exit 2; `--env host env install dev` fails exit 2.
  - `tui_exec` child args test asserts `--env` forwarded and `--plain`/`--no-mouse`/
    `--no-color` absent.
  - `clean_env_strips_host_cargo_home_and_rustup_home_for_pixi`: provider delta without
    `CARGO_HOME`/`RUSTUP_HOME` does not inherit host values; `HOME`/`TMPDIR` retained;
    system provider receives host `PATH`/`CARGO_HOME`/`RUSTUP_HOME`; adapter resolves
    fake `cmake`/`cargo` only from provider prefix while host PATH lacks it.
  - `frozen_verify_never_invokes_pixi_or_conda_and_uses_activation_cache`: locked
    materialize writes cache with `CC`/`CXX`; frozen trace unchanged, child sees cached
    activation vars, and prefix-present/no-cache fixture still succeeds with static
    delta; corrupt/stale cache fails with provider verify code; existing vertical/
    g1a_review/t2a2_deps frozen trace assertions remain green.

- [ ] **Step 2: Run the narrow tests and confirm red**:
  `cargo test --locked -p polyorch-cli --test d82_env -- --test-threads=1` and provider
  unit tests; observe failures for missing `--env`, host PATH leakage, missing activation
  vars, and frozen filtering.

- [ ] **Step 3: Implement the helper, provider activation capture, lock/frozen scoping,
  run/clean-env wiring, and flag forwarding.** Update fake pixi shims in all existing
  test files to answer `shell-hook --json` with empty environment variables unless the
  test overrides it; update fake conda shims accordingly.

- [ ] **Step 4: Run targeted suites and verify green**: `d82_env`, `g1a_review`,
  `t1b4_contract`, `t2a1_plugins`, `t2a2_deps`, `t2a2_exec`, `t2a2_mcp`, `t2a2_tool`,
  `t2b_adapters`, `vertical`, `polyorch-providers` unit tests, `polyorch-lock` tests.

- [ ] **Step 5: Commit (C9 shape)**:
  `feat(env): add env binding override and clean activation env` (DCO `-s`).

### Task 2: Doctor metadata, bound-env tool/compiler checks, query additive fields

**Files:**
- Modify: `crates/polyorch-cli/src/main.rs` (`doctor`, `list`, `describe`, `env show`)
- Modify: `crates/polyorch-cli/src/tui.rs` (`render_query` describe/list text if fields
  added there)
- Modify: `schemas/query.schema.json` (required: add `deps`/`exec` to list data,
  `env`/`exec`/`deps` to describe data, doctor check metadata fields and reconcile
  existing `detail` field + `error` status under `additionalProperties:false`), update
  `tests/golden/schema-freeze.json`, `tests/fixtures/schema/expected-errors.json` and
  all golden/fixtures through existing freeze scripts; add `--env` to
  `tests/golden/contract-freeze.json` and regenerate `docs/governance/contract-freeze.md`
  with `python3 scripts/ci/check-diagnostics.py --write`; update diagnostics coverage if
  any code is added (prefer existing codes).
- Test: `crates/polyorch-cli/tests/t1b4_contract.rs`, `t2b_adapters.rs`,
  `d82_env.rs`, `d82_doctor.rs` (new).

**Interfaces:**
- `query_data("list")` keeps existing keys and adds sorted `deps: Vec<String>`,
  `exec: Vec<String>` keys from config tables.
- `describe target:<id>` / `describe task:<id>` add resolved `env`, `exec`, and optional
  `deps` binding ids (strings) using `--env` override; artifact describe unchanged.
- `doctor` check objects remain `{name,status,detail?,hint?}` and add additive fields:
  - `env:<id>`: `provider`, `manifest?`, `lockfile?`, `environment?`, `prefix?`, `active`
    (bool).
  - `deps:<id>`: `provider`, `manifest?`, `lockfile?`, `profile?`, `triplet?`, `active`.
  - `exec:<id>`: `provider`, `active`.
  - target checks use bound env search dirs: system -> host `PATH`; pixi ->
    `<root>/.pixi/envs/<env>/bin`; conda -> `<root>/.polyorch/envs/conda/<env>/bin`;
    missing prefix is a hint to materialize the selected env; tool lookup is exact
    executable in those dirs; for `adapter="cmake"` additionally require a C compiler
    (`cc|gcc|clang|*-cc|*-gcc|*-clang`) and C++ compiler
    (`c++|g++|clang++|*-c++|*-g++|*-clang++`) in the same dirs; warn with hint naming the
    env id and missing compiler. Version detail probing stays gated by
    `!flags.no_subprocess_probes` and uses the bound env PATH.
- `doctor --env <id>` validates override, marks only that env `active: true`; without
  override active is true for envs resolved by targets/tasks/defaults (all referenced
  ids), others false. `active` also applies to deps/exec as true when bound/referenced.
- Add top-level doctor check `pixi`: status ok when sibling bundled pixi executable is
  present (`detail: "bundled <version>"` from pinned catalog or `pixi --version` gated
  by probe flag), warn when only host PATH pixi is found, error when absent; this is the
  field consumed by release smoke.
- All doctor checks remain read-only; no pixi/conda shell-hook subprocess under
  `no_subprocess_probes`.

- [ ] **Step 1: Write failing tests** in `d82_doctor.rs`:
  - `list_and_describe_include_resolved_bindings_and_override`: list has `deps`/`exec`;
    describe target shows `env/exec/deps`; `--env other` changes describe env; unknown
    env fails exit 2.
  - `doctor_reports_env_provider_metadata_and_active_marker`: pixi/system/deps/exec
    fields present; active marker follows `--env` and default references; no `.polyorch`
    or lockfile write.
  - `doctor_checks_tools_inside_bound_pixi_prefix_not_host_path`: fake prefix has
    `cmake`/`cc`/`c++` ok even when host PATH has none; missing prefix warns; cmake target
    missing `c++` warns and names env; host PATH falsy fallback rejected.
  - `doctor_no_subprocess_probes_in_tui_mode`: fake pixi/conda shell-hook trace remains
    empty when `no_subprocess_probes=true` (call through TUI/plain path).
  - `list_and_describe_additive_fields_keep_existing_contract`: existing fields unchanged
    for callers/tests.

- [ ] **Step 2: Run red**:
  `cargo test --locked -p polyorch-cli --test d82_doctor -- --test-threads=1`.

- [ ] **Step 3: Implement additive query/doctor fields and bound-env tool checks.**

- [ ] **Step 4: Verify green**: `d82_doctor`, `t1b4_contract`, `t2b_adapters`,
  `vertical`, schema/golden checks (`python3 scripts/ci/validate-schemas.py`,
  `python3 scripts/ci/check-schema-golden.py`), update freeze files if schema changed.

- [ ] **Step 5: Commit**: `feat(doctor): expose environment bindings and tool checks`.

### Task 3: Node explicit package-manager selector

**Files:**
- Modify: `crates/polyorch-config/src/lib.rs`, `schemas/polyorch.schema.json`
- Modify: `crates/polyorch-adapters/src/language.rs`
- Create: `tests/fixtures/languages/node-npm/{package.json,package-lock.json,packages/core/package.json}`,
  `tests/fixtures/languages/node-yarn/{package.json,yarn.lock,packages/core/package.json}`
- Modify: `crates/polyorch-adapters/tests/language_adapters.rs`,
  `crates/polyorch-cli/tests/t2b_adapters.rs`,
  `crates/polyorch-cli/tests/d78_examples.rs` (Node fake command expectations remain
  pnpm default), `tests/fixtures/schema/expected-errors.json` if negative schema fixture
  added.
- Modify docs later in Task 6.

**Interfaces:**
- `Target.package_manager: Option<String>`; config validation rejects it on non-`node`
  adapters and values other than `pnpm|npm|yarn` with
  `POLYORCH_CONFIG_INVALID_VALUE`; schema adds `package_manager` string enum.
- `LanguageSelector.package_manager: Option<String>`; `LanguageAdapter::node` defaults
  to `pnpm`; selector JSON includes `package_manager`; context key/identity includes it.
- Lock discovery is fixed by selected manager (no auto-detect):
  - `pnpm`: `pnpm-lock.yaml` (existing validation + `pnpm-workspace.yaml`/workspace
    members).
  - `npm`: `package-lock.json` or `npm-shrinkwrap.json`; valid JSON object with numeric
    `lockfileVersion` (>=1) and either `"packages"` object containing a `""` entry or
    `"dependencies"` object; workspace member paths discovered from `package.json`
    `workspaces` array/object `packages` and must appear under `packages` keys when
    `packages` is present.
  - `yarn`: `yarn.lock`; non-empty; classic header `# yarn lockfile v1` with at least one
    entry, or Berry-compatible content with `__metadata:` and at least one non-metadata
    package entry; workspace member paths from `workspaces`; the parser records
    classic-vs-Berry from the lock content (format choice within the explicitly selected
    yarn manager, never manager auto-detection). Node workspace parsing reads sibling
    `pnpm-workspace.yaml` only when selected manager is `pnpm`; npm/yarn use only
    `package.json` `workspaces`.
- Commands:
  - `pnpm`: existing `pnpm [--filter <pkg>] run <verb>`, `pnpm [--filter <pkg>] pack
    --pack-destination <build>`.
  - `npm`: `npm [--workspace <pkg>] run <verb>` (test uses `run test` to match script
    map; if script missing same failure behavior), pack `npm pack [--workspace <pkg>]
    --pack-destination <build>`; clean removes adapter build root.
  - `yarn`: `yarn [workspace <pkg>] run <verb>` (root `yarn run <verb>`); pack uses
    `--filename <build>/<pkg-or-name>.tgz` for classic v1 lock and `--out
    <build>/<pkg-or-name>.tgz` for Berry lock (sanitize name to `[A-Za-z0-9._-]`,
    reject path separators); clean removes build root.
  - Locked/frozen keep existing no-install behavior and native lock digest checks; all
    three managers reject invalid/missing locks under `--locked`/`--frozen`.
- Program names are `pnpm`/`npm`/`yarn` resolved from the clean env PATH; `doctor`
  target tool mapping uses selected manager (default pnpm; npm/yarn hint accordingly).

- [ ] **Step 1: Write failing tests.**
  - Config/schema tests: valid node selectors accepted; non-node and bad values rejected
    with exit 2/config error; default omitted => pnpm.
  - Adapter tests for all three managers: parsed members, lock required under
    locked/frozen, malformed/mismatch locks rejected, generated command specs for
    build/test/pack/clean with and without `package`, foreign lock file present does NOT
    switch manager (e.g., npm selector ignores `pnpm-lock.yaml`).
  - CLI integration via fake tool shims in selected env prefix: trace asserts exact
    npm/yarn/pnpm commands; `--locked`/`--frozen` exit/diagnostic behavior; doctor hint
    names selected missing manager.
- [ ] **Step 2: Run red**:
  `cargo test --locked -p polyorch-adapters --test language_adapters`,
  `cargo test --locked -p polyorch-cli --test t2b_adapters -- --test-threads=1`.
- [ ] **Step 3: Implement config/schema/adapter/doctor mapping.**
- [ ] **Step 4: Verify green**: both adapter/CLI suites, schema validation/golden, full
  `cargo test -p polyorch-config -p polyorch-adapters`.
- [ ] **Step 5: Commit**: `feat(node): add explicit package manager selector`.

### Task 4: Root and tutorial pixi environments and tests

**Files:**
- Create: `pixi.toml`, `pixi.lock`
- Create: `examples/tutorial/pixi.toml`, `examples/tutorial/pixi.lock`
- Modify: `polyorch.toml`, `examples/tutorial/polyorch.toml`,
  `examples/tutorial/cpp/CMakePresets.json`
- Modify: `crates/polyorch-cli/tests/d78_examples.rs`,
  `crates/polyorch-cli/tests/d78_selfhost.rs`,
  `crates/polyorch-cli/tests/tui_view.rs` (if snapshot markers change),
  `crates/polyorch-cli/tests/d82_pixi_workspaces.rs` (new)
- Modify: `scripts/check-tree-hygiene.py` (ROOT_ALLOWED adds `pixi.toml`, `pixi.lock`;
  self-test covers the new allowlist), `.gitignore` (replace blanket
  `examples/*/pixi.lock` ignore with an explicit allowed `examples/tutorial/pixi.lock`),
  `scripts/ci/validate-workspace-fixtures.py` (assert root
  `env.dev.provider == "pixi"` and manifest/lock paths exist; update self-test).

**Environment manifests:**
- Root `pixi.toml`: `[workspace] name="polyorch"`, channels `["conda-forge"]`,
  platforms `["linux-64"]`; `[dependencies] rust = "==1.100.1"`, `c-compiler = "*"`;
  confirm rust package provides `cargo`/`rustc` and check `rustfmt`/`clippy`; if either
  component is missing, stop and report the blocker instead of claiming it works.
- Root `polyorch.toml`: replace `[env.host] system` with
  `[env.dev]\nprovider="pixi"\nmanifest="pixi.toml"\nlockfile="pixi.lock"\nenvironment="default"`;
  `[defaults] env="dev"`. `bootstrap.sh` and `rust-toolchain.toml` unchanged.
- Tutorial `pixi.toml`: channels conda-forge, platforms linux-64; dependencies:
  `cmake`, `ninja`, `c-compiler`, `cxx-compiler`, `rust = "==1.100.1"`, `python = ">=3.8"`,
  `uv`, `nodejs`, `pnpm`, `dotnet-sdk = "8.*"` (if conda-forge lacks linux-64 dotnet-sdk
  8.x compatible with `net8.0`, stop and report; do not silently change tutorial TFM).
  Add `"generator": "Ninja"` to `examples/tutorial/cpp/CMakePresets.json`.
- Tutorial `polyorch.toml`: `[env.dev]` becomes
  `provider = "pixi"`, `manifest="pixi.toml"`, `lockfile="pixi.lock"`,
  `environment="default"`; `[defaults] env="dev"` unchanged.
- Generate both lock files with the pinned pixi binary (`pixi lock` in each workspace);
  commit `pixi.lock` as generated. Never hand-edit lock files. Verify in a temp copy
  (or clean checkout) with network available once:
  - `pixi install --locked` succeeds for root and tutorial;
  - root: `POLYORCH_PIXI`/PATH includes real pixi copied as sibling or use
    `target/debug/polyorch build target:self` after `pixi install --locked`; run
    `pixi run cargo build --locked`/`polyorch build target:self` with clean env; verify
    version `rustc --version`/`cargo --version` = 1.100.1 and vendored QuickJS compiles;
  - tutorial six targets: `build/test` for `cpp`, `rust`, `dotnet`, `python`, `node_js`,
    `node_ts` using `target/debug/polyorch --manifest ... build/test target:<id>`;
    record commands/results in D82 evidence. Use `--env` where needed and ensure pixi env
    has required tools; missing tool errors mention env.
- Tests: d78 tests must remain hermetic/offline; create helper `fake_pixi_env(ws)` in
  d78_examples/d78_selfhost/d82_pixi_workspaces that writes executable `pixi` shim in
  PATH: `install` creates `.pixi/envs/default/bin`, `shell-hook --json` prints empty env
  JSON, fake tools (`uv`,`pnpm`,`dotnet`,`cargo`,`cmake`) live in
  `.pixi/envs/default/bin`; update d78 expectations to trace from fake tools; root
  selfhost list/plan works with committed root pixi.lock; plan/doctor do not write
  `pixi.lock`/`polyorch.lock`/`.polyorch` (existing read-only assertion).
- Add test `default_root_and_tutorial_configs_use_pixi_with_committed_locks`: parse TOML,
  check provider/fields and lock/manifest files present; `pixi.lock` non-empty; tutorial
  targets all resolve env dev.

- [ ] **Step 1: Write failing tests** in `d82_pixi_workspaces.rs` and update d78 tests
  to expected pixi config/fake boundary first; run red.
- [ ] **Step 2: Solve locks and implement config/manifests/test shims; remove ignored
  tutorial runtime artifacts (`.polyorch/`, `polyorch.lock`, `.pixi/`) before tests/clean
  checkout checks; verify local real builds six targets + root self; if environment
  solve/build fails on a stack, stop and report blocker before weakening config.**
- [ ] **Step 3: Verify green**:
  `cargo test --locked -p polyorch-cli --test d78_examples --test d78_selfhost --test d82_pixi_workspaces -- --test-threads=1`
  and record real commands in evidence draft.
- [ ] **Step 4: Commit**: `feat(env): default root and tutorial workspaces to pixi`.

### Task 5: Bundled pixi in release artifacts

**Files:**
- Modify: `scripts/ci/pins.json` (add `pixi` pin: version `0.87.0`, url
  `https://github.com/prefix-dev/pixi/releases/download/v0.87.0/pixi-x86_64-unknown-linux-musl.tar.gz`,
  sha256 `8b101f60fcd7a3792e5788f92477f9e5d77ab7aa57f30ab25e244fbf7bac6aa7`,
  source/checked date; keep synchronized with `crates/polyorch-cli/src/tool.rs` catalog),
  `scripts/release/build-release.sh`, `scripts/ci/check-release-metadata.py`,
  `scripts/ci/release-smoke.sh`, `scripts/ci/old-glibc-smoke.sh`,
  `scripts/ci/test-release.sh`, `scripts/ci/test-release-smoke.sh`,
  `scripts/ci/dependency_license_manifest.py`,
  `THIRD_PARTY_NOTICES`, `docs/governance/dependency-license-manifest.json` (regenerate
  via script), `.github/workflows/release.yml` only if needed.
- Modify: `crates/polyorch-providers/src/pixi.rs` and
  `crates/polyorch-cli/src/main.rs` (pixi program resolver shared: sibling `pixi` next to
  `current_exe` if executable, else `"pixi"` from PATH; expose `PIXI_PROGRAM_ENV`?
  no new flag; tests use `with_program`/sibling fixture).
- Test: `crates/polyorch-providers/src/pixi.rs` unit tests, `t1b4_contract.rs`,
  `scripts/ci/test-release.sh`, `scripts/ci/check-release-metadata.py` self-test,
  `scripts/ci/release-smoke.sh` (minimal rootfs with bundled pixi `--version`).

**Contracts:**
- Release archive contains `pixi` beside `polyorch` (mode executable, non-empty) and
  `release-metadata.json` includes `bundledTools: [{"name":"pixi","version":"0.87.0",
  "sha256":"<catalog sha>"}]`; required archive set updated; `build-release.sh --pixi
  PATH` supports offline/local staging; default path downloads pinned URL with pinned
  SHA-256 verification (fail on mismatch/download error) and stages it. Both
  `test-release.sh` and `test-release-smoke.sh` pass a local fake `--pixi` fixture
  (prints `pixi 0.87.0` on `--version`) so the system lane stays offline; fixture repos
  need no extra pin files when `--pixi` is supplied.
- `THIRD_PARTY_NOTICES` adds the full upstream Pixi BSD-3-Clause notice, source URL,
  checked date `2026-12-23`, and pinned SHA-256; `dependency_license_manifest.py` gains
  a top-level `bundled` array entry schema/check (`name`, `version`, `license`, `url`,
  `sha256`, `checked`) required to name Pixi/BSD-3-Clause and kept separate from Cargo
  `thirdParty`; regenerate `docs/governance/dependency-license-manifest.json`.
  `check-release-metadata.py` rejects missing/empty/non-executable `pixi`, missing
  `bundledTools`, wrong `bundledTools` digest, and missing Pixi/BSD-3-Clause notice;
  self-tests cover all four negatives.
- `release-smoke.sh` in pinned minimal rootfs (no Python/Node/Rust/C) verifies
  `/opt/polyorch/pixi --version` contains `0.87.0` and `polyorch doctor` sees bundled pixi
  (without host pixi in rootfs); old-glibc smoke also checks `pixi --version` runs.
- Pin synchronization test: `crates/polyorch-cli/src/tool.rs` unit test reads
  `scripts/ci/pins.json` and asserts the built-in catalog pixi version/url/sha256 match
  the pin; `dependency_license_manifest.py` self-tests add missing/wrong Pixi notice and
  bundled-entry negatives.
- Runtime resolver: `resolve_pixi_program()` returns sibling executable if present else
  `pixi` from host PATH; provider materialize/install and materialize shell-hook use it
  (verify reads cache/static and never invokes provider); doctor check `pixi`
  reports `bundled 0.87.0` detail or host path/hint; tests prove sibling wins even when
  PATH has different fake pixi, and host fallback still works in dev tree.
- No `pixi-unpack` or environment archive in default release; `tool.rs` catalog remains
  explicit managed store (`polyorch tool install`) only.

- [ ] **Step 1: Write failing tests** (`t1b4_contract`/`pixi` resolver precedence,
  `check-release-metadata.py` self-test required member/exec bit/`bundledTools`/digest/
  notice negatives, `dependency_license_manifest.py` bundled-entry self-test, archive
  builder with local fixture `--pixi` in `test-release.sh` and
  `test-release-smoke.sh`, release-smoke asserts `pixi --version`=0.87.0 and doctor
  `pixi` check `detail` starts `bundled`); run red.
- [ ] **Step 2: Implement release pin/download/stage/checks/smoke and resolver.**
- [ ] **Step 3: Verify**: `python3 scripts/ci/check-licenses.py --self-test && ...`,
  `python3 scripts/ci/check-release-metadata.py` self-test, `bash
  scripts/ci/test-release.sh` (with local fake pixi fixture in test), `bash
  scripts/ci/release-smoke.sh`/`old-glibc-smoke.sh` when environment supports local
  archive test (record actual commands/results; no remote CI claim).
- [ ] **Step 4: Commit**: `feat(release): bundle pinned pixi binary`.

### Task 6: TUI Environments/Dependencies/Execution nodes, details, docs, evidence

**Files:**
- Modify: `crates/polyorch-cli/src/tui_fullscreen.rs`, `tui.rs`, `tui_exec.rs`,
  `crates/polyorch-cli/tests/tui_exec.rs`, `crates/polyorch-cli/tests/tui_view.rs`,
  `polyorch.sh` (tui_usage), `scripts/check-entry.sh` only if help terms change.
- Modify: `docs/derived/cli.md`, `docs/derived/outline.md`, `docs/architecture.md`,
  `docs/derived/environment.md`, `docs/derived/adapters.md`, `docs/tutorials.md`,
  `README.md`, `README_zh.md`, `examples/README.md`, `examples/tutorial/README.md`,
  `docs/plans/README.md` (remove stale "pending adjudication closure"), `polyorch.sh`
  (`--env` added to value-flag skip list and usage), `scripts/check-entry.sh` (cover
  `tui --env dev` passthrough and no positional rewrite), `crates/polyorch-cli/src/tui.rs`
  (render_query additions),
  `.agents/memorys/status.md`, `.agents/memorys/decisions.md` (D82 landed addendum),
  `docs/governance/CONTEXT-BUDGET.md` via sync.
- Create: `docs/governance/d82-toolchain-evidence.md`.

**TUI contract:**
- `NodeKind` adds `Env`, `Deps`, `Exec` (prefixes `env`, `deps`, `exec`; section titles
  `Environments`, `Dependencies`, `Execution`); `WorkspaceModel` adds `deps_ids`,
  `exec_ids`, env/deps/exec metadata from doctor checks, and active env id; `list` query
  supplies env/deps/exec ids; initial startup (`tui_fullscreen::run`/`App::from_queries`)
  and refresh both query list+graph+doctor and only apply if all read-only queries succeed
  atomically (same behavior as graph error), so initial PTY launch already has env/tool
  details.
- Outline order: `Targets`, `Tasks`, `Environments`, `Dependencies`, `Execution`; all
  sections always visible with counts and an inert `-` row when empty (aligning with
  D82 ruling 1's nonzero/`-` option). Env/deps/exec nodes are leaf rows; no expander;
  section collapse state persists across refresh; config nodes are filterable by
  id/prefix/kind (`pixi`, `env`, `vcpkg`, etc.), selectable, mouse-clickable, and never
  execute target/palette actions.
- Details for config nodes show from doctor (`status`, `provider`, `manifest`, `lockfile`,
  `environment`, `prefix`, `active`, `hint`, `-` for absent); active env marker `[active]`
  in env row/details; target/task Details add `env: <id> (<provider>)`,
  `exec: <id> (<provider>)`, `deps: <id> (<provider> or -)`, and `tool: <name> <status>`
  + `tool hint: ...` from target doctor check (or `-` if absent).
- Action Palette: on Env/Deps/Exec selection, target actions remain visible but disabled
  with reason `read-only config node selected`; `b/t/p/r/c/x` no-op with status message;
  no arbitrary shell; no new action entries.
- Full-screen safe flags: `tui_fullscreen::run` must clone flags with
  `no_subprocess_probes=true` for every read-only query/doctor/describe/refresh and
  execution child invocation, and tests assert no version probe subprocess runs even when
  host tool is present.
- Line mode (`--plain`/non-TTY) remains existing target/task snapshot/REPL; update docs
  and tests for `list` additive fields; no new state writes.
- Docs markers: update `tui_view.rs` marker lists and `polyorch.sh` help to include
  `Environments (`, `Dependencies (`, `Execution (`, `--env`, provider/tool hint wording;
  add `docs_no_forbidden_d82_claims` contract test that docs/tutorials/wrapper do not
  advertise `polyorch --offline`, `provider = "pip"` as supported, or default
  `pixi-unpack`/prepacked environments; update `docs/derived/cli.md`/`tutorials.md`/
  `environment.md`/`adapters.md` with active env switching, on-demand pixi provisioning,
  clean target activation, Node manager selection, and read-only display; preserve
  `Client ordering` MCP->TUI->IDE and D81 markers.
- Tests (unit + PTY):
  - `workspace_model_includes_env_deps_exec_sections_and_doctor_metadata`
  - `outline_shows_config_sections_counts_and_empty_dash_states`
  - `config_node_details_show_provider_manifest_lock_active_and_hints`
  - `config_nodes_filter_by_id_kind_provider_and_preserve_refresh_state`
  - `config_nodes_ignore_target_actions_and_palette_marks_disabled`
  - `mouse_click_wheel_and_scrollbar_work_on_config_sections`
  - `target_details_show_resolved_bindings_and_active_env_marker`
  - `refresh_atomically_swaps_doctor_and_config_rows_without_state_writes`
  - PTY `tty_fullscreen_environment_nodes_and_active_env`: launch with `--env`,
    select env row, assert details/status, `q` exit 0, no `.polyorch`/lock writes by TUI
    read-only path; mouse/keyboard smoke.
- Evidence + negative proofs: create `docs/governance/d82-toolchain-evidence.md`
  recording all acceptance A1-A8 commands/results, real local build results from Task 4,
  release smoke results from Task 5, including at least these planted single-defect
  proofs (red then restored green): (1) omit `--env` override validation, (2) allow
  host PATH append in target env, (3) drop pixi activation env from outcome, (4) ignore
  active env in frozen provider check, (5) doctor checks host tool instead of bound env,
  (6) omit cmake C++ compiler check, (7) accept non-node `package_manager`, (8) ignore
  npm lock validation, (9) auto-detect pnpm lock despite npm selector, (10) reverts
  tutorial env to system, (11) root env remains system, (12) release archive omits pixi,
  (13) release metadata accepts non-executable pixi, (14) sibling pixi resolution falls
  back to host PATH, (15) TUI hides Environments section, (16) TUI config details omit
  provider/active, (17) config node executes target action, (18) refresh clears config
  selection/filter state, (19) TUI doctor triggers shell-hook subprocess, (20) TUI writes
  polyorch.lock on refresh, (21) remove docs marker `Environments (`, (22) add forbidden
  `--offline` claim/docs marker, (23) add pip provider claim, (24) drop `--env` from
  child args, (25) update status/AGENTS budget overflow, (26) omit `pixi` from
  `THIRD_PARTY_NOTICES`/manifest bundled entry, (27) accept wrong/missing `bundledTools`
  digest, (28) accept non-executable/missing `pixi` in release smoke, (29) omit `pixi`
  sibling resolution and use host PATH, (30) drop `--env` from `polyorch.sh` value-flag
  skip list.

- [ ] **Step 1: Write failing TUI/unit/PTY tests and docs marker updates; run red.**
- [ ] **Step 2: Implement model/rows/details/palette/filter/mouse/doctor integration.**
- [ ] **Step 3: Before editing resident memory, trim handwritten `status.md`/
  `AGENTS.md` text to <=7900 B/<=16350 B using current bytes as baseline; update docs,
  wrapper help, contracts, evidence; sync generated layers (`agents-cli sync`,
  `context-budget-check --write`, `decisions_archive.py --write-index`); verify exact
  byte counts in evidence.**
- [ ] **Step 4: Run D81/D82 targeted tests plus planted negative proofs; record red/green
  evidence.**
- [ ] **Step 5: Commit**: `feat(tui): show environment and tool bindings` + docs/evidence
  commit if separate (`docs(d82): record toolchain evidence`).

## Acceptance Matrix

- **A1 `--env` and active provider selection:** `d82_env` override tests, active-only
  materialization trace, frozen active-env behavior, unknown/conflict exit 2, child args.
- **A2 clean target env + activation:** provider unit tests, fake pixi/conda activation,
  clean PATH no host fallback, deps merge, missing tool failure; existing task clean-env
  test remains green.
- **A3 doctor/query metadata:** `d82_doctor` checks, `list`/`describe` additive fields,
  bound-env tool/compiler checks, no subprocess/write under TUI mode; schema/golden checks
  green.
- **A4 Node package manager:** config/schema validation, pnpm/npm/yarn lock + command
  fixtures, locked/frozen, no auto-detect, doctor hint; existing pnpm tutorial unchanged.
- **A5 pixi workspaces:** committed root/tutorial pixi manifests/locks, defaults pixi,
  bootstrap unchanged, hermetic d78 tests with fake pixi, real local six-target + root
  self build recorded; blockers reported rather than weakened.
- **A6 bundled pixi release:** archive/checksum/metadata/notices/executable checks,
  resolver sibling-over-host tests, minimal-rootfs smoke runs bundled pixi, no pixi-unpack
  or prepacked env in release.
- **A7 TUI config display:** outline/filter/click/wheel/scrollbar/details/action-disabled/
  active marker/PTY test, no state writes, line-mode contract preserved, docs markers.
- **A8 docs/gates/evidence:** D82 docs updated, D82 decision addendum, evidence file with
  A1-A8 + >=25 planted red/green proofs, `cargo fmt --all -- --check`, `cargo clippy
  --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`,
  six local lanes, `bash scripts/check.sh --strict` 38 legs, docs links/doc examples/
  budgets green.

## Review Round 1 Disposition (fresh-context panel, 2026-12-23)

Two independent read-only reviewers (Correctness; Evidence/Devil's Advocate) reviewed the
first revision. All Blocking and High findings were incorporated into this revision:
missing root/tutorial gate updates (`.gitignore`, `check-tree-hygiene.py`,
`validate-workspace-fixtures.py`); frozen no-tool-invocation contract preserved via
private activation cache instead of invoking pixi/conda under `--frozen`; active-env
threading through `expected_lock`/`env install`/both frozen env checks; release smoke
fixture and doctor bundled-pixi check; schema/query/contract goldens reconciliation;
Yarn classic vs Berry pack flags and pnpm workspace gating; TUI empty-section wording
aligned to `-`; initial TUI doctor query; full-screen `no_subprocess_probes`; wrapper
`--env` skip list; env-show/unknown-override/query coverage; provenance `envBindings`
clarification; Pixi license `bundled` schema/notices/pin-sync/self-tests; budget trim
step; rollout/review/rollback; 30 planted negative proofs recorded. Open items remain
the external resolution/build verification gates in Task 4 and Task 5.

## Rollout, Review, and Rollback

- Each task lands as its own DCO commit on `next` only after its targeted tests are green;
  after each task, a fresh-context reviewer checks that task's diff/spec before starting
  the next task. After Task 6, run one whole-branch fresh-context review and record its
  disposition in the evidence file before marking D82 complete.
- Task ordering gate: if Task 4 real pixi lock solve or any six-target/root build fails,
  stop before Task 5/6 config/docs propagation, report exact failing command/tool/package,
  and wait for a new ruling; never weaken tutorial targets or silently fall back to
  `system`.
- Rollback: revert the offending task commit with `git revert` (or restore files from
  HEAD), regenerate/restore `pixi.lock` only through pixi/committed git state (never hand-
  edit locks), re-sync generated layers (`agents-cli sync`, `context-budget-check
  --write`, `decisions_archive.py --write-index`), and rerun affected gates. Keep the
  D82 plan/evidence status honest about what remains landed.
- No push, public release, or remote CI claim by the implementing agent; release smoke
  tests run locally with fixture pixi unless the user explicitly authorizes network/release
  work.

## Open Items / Known Risks

- Conda-forge linux-64 resolution is a hard gate: Rust `1.100.1` including
  `rustfmt`/`clippy`, C/C++ compilers via `c-compiler`/`cxx-compiler`, `cmake`, `ninja`,
  `python`, `uv`, `nodejs`, `pnpm`, and `dotnet-sdk` 8.x compatible with tutorial
  `net8.0`. If a package/component is unavailable or incompatible, stop and report the
  blocker; do not silently change tool scope or tutorial target frameworks.
- `pixi shell-hook --json` may write/upgrade `pixi.lock` if invoked in an unsafe state;
  materialize path must pass `--locked`, snapshot/reject mutations, and read-only/frozen
  paths must never call it.
- Conda activation capture via `conda run --prefix <absolute> ... /usr/bin/env -0` is
  materialize-only linux-x64 scope; keep timeout/failure explicit and test fake boundary;
  frozen uses cache or static delta without invoking conda.
- Multiple `[env.*]` bindings change lock/provider-status assumptions in
  `polyorch-lock`; verify existing lock/frozen tests remain green and no unused binding
  blocks selected `--env`.
- Bundled pixi adds about 77 MB uncompressed / tens of MB compressed per release archive
  (BSD-3-Clause notice, checksum/attestation coverage); release gates must stay honest in
  minimal rootfs.
- Deferred by ruling: `pixi-unpack`/prepacked environments, fully offline `--offline`
  flag, plain `requirements.txt`/pip adapter mode, pip provider, broader package-manager
  selector beyond Node, additional platforms beyond Linux x64.


## Implementation Addendum (2026-12-23)

Task 4 real-build gate approved A1+A2: `binutils = "*"` added to root/tutorial
`pixi.toml`; activation retains only provider-prefix PATH entries and permits `DOTNET_*`
and `CARGO_TARGET_*_LINKER`. Additional real-build fixes: three-part `glibc_min` accepted
by core/config/schema validators; ELF artifact libstdc++ checks use the selected provider
environment's `libstdc++.so.6` when present; tutorial Python adds setuptools src layout
and dev pytest dependency with regenerated `uv.lock`. Commits and acceptance evidence are
recorded in `docs/governance/d82-toolchain-evidence.md`.
