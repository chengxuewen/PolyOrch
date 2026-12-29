# Bindings Example and Web UI Implementation Evidence

> Local implementation record for
> [`../plans/bindings-example/PLAN.md`](../plans/bindings-example/PLAN.md)
> (2026-12-29; branch `next`). No push, public tag/release, or remote CI claim.
> All real-tool results below were observed on the local Linux x64 host with the
> workspace Pixi environment; blocked/unverified items are stated explicitly.

## Implemented Scope

- **R1 clean planning fix:** `crates/polyorch-core/src/graph.rs` does not attach
  target-level `needs` to `target:<id>#clean` nodes; explicit clean action
  prerequisites remain rejected by `validate_clean_plan`. Regression test
  `graph::tests::clean_action_ignores_target_build_needs`; design clarification
  in `docs/plans/target-actions/DESIGN.md`.
- **R12 task-based selective build/install composition (2026-12-29; supersedes
  R11 `bindings_dist` target; historical in R12 task shape, superseded by
  R13/H1):** removed the always-all CMake distribution target/project after
  user feedback; added explicit `build_*` / `pack_*` group tasks and
  `install_*` group/copy/exec tasks in `examples/bindings/polyorch.toml` over
  fixed `dist/install/bindings/`. Task installs were artifact staging with
  atomic file copy, `cmake -E copy` for Cargo's hardlinked core `.so`, and
  reset+`copy_directory` for SDK directory leaves; no managed install
  prefix/ledger/transaction/confirm semantics. Static metadata lives under
  `examples/bindings/packaging/`.
- **R13/H1 per-target install actions + thin combination tasks (implemented
  locally 2026-12-29; supersedes R12 task shape after expert-panel-review
  revision):** `cpp_util`/`c_binding`/`cpp_binding` use native managed CMake
  install with per-target prefixes `dist/install/bindings/<target>/`;
  `rust_core`/`python_binding`/`csharp_binding`/`node_binding`/`web_ui` bind
  the standard `install` verb to a custom JS action
  `packaging/install_member.js` (non-managed) with binding `args`, exact
  per-target `outputs`/`prefix`, `POLYORCH_INSTALL_PREFIX`, preflight
  exact-slot/symlink/source validation, binary copy for the hardlinked core
  `.so`, and destructive leaf reset/copy (partial-on-failure documented).
  Removed all 44 R12 tasks and kept four thin group tasks (`install_native`,
  `install_native_web`, `install_python_csharp`, `install_all`) with only
  `target:<id>#install` needs. Updated `packaging/members.json` to H1
  per-target layout, installed as `metadata/members.json` in every prefix;
  `web_ui` installs web-only artifacts; CMake C/C++ install rules add core
  runtime files; `polyorch.lock` regenerated through tooling after script/
  CMake finalization. TUI/describe use existing fields only (Install enabled
  for all eight targets; tasks remain `task.run` only; no prefix/managed
  marker added). No core/CLI/TUI/schema/diagnostic change.
- **`examples/bindings/` workspace (`bindings-example`):** CMake C++ utility
  library `cpp_util` with PIC static library, C ABI shim, CTest/demo executable
  `cpp_util_demo`, and installable SDK; Cargo Rust core `polyglot_core` with
  `build.rs` SDK link, `rlib`/`cdylib`/`staticlib`, CLI parity binary, C ABI
  header, and unit tests; C/C++/Python/C#/JS-TS Node bindings and usage
  examples; local Node HTTP bridge (`web/server.mjs`) plus zero-dependency
  TypeScript browser UI (`web/src/app.ts` compiled to the adapter build root).
- **Workspace wiring:** `examples/bindings/polyorch.toml` with eight targets
  (`cpp_util`, `rust_core`, `c_binding`, `cpp_binding`, `python_binding`,
  `csharp_binding`, `node_binding`, `web_ui`) with per-target `install` actions
  plus four thin combination group tasks, explicit typed `needs`, default
  Pixi environment; generated locks `polyorch.lock`, `pixi.lock`,
  `rust-core/Cargo.lock`, `bindings/python/uv.lock`,
  `bindings/node/pnpm-lock.yaml`, `web/pnpm-lock.yaml`; committed
  `bindings/csharp/packages.lock.json`.
- **Automation/docs:** `crates/polyorch-cli/tests/bindings_example.rs`;
  `crates/polyorch-cli/tests/example_log_matrix.rs` bindings golden split and
  R1 clean-accounting update; `tests/golden/log-contract/bindings.json`;
  `scripts/ci/validate-workspace-fixtures.py` bindings validation and
  self-test mutations; `scripts/ci/test-examples-real.sh` shared-workspace
  `bindings` flow, parity assertions, bounded web server smoke, locked checks,
  and bindings missing-tool self-test; `examples/bindings/README.md`,
  `examples/README.md`, `docs/tutorials.md`, `docs/derived/adapters.md`,
  `.gitignore`, plan index, and context-budget inventory refresh.

## Verification Results

| Check | Command | Result |
|---|---|---|
| Workspace tests | `cargo test --workspace --locked` | rc=0; **799 passed** across 58 test binaries, 0 failed/ignored |
| CLI bindings contract | `cargo test -p polyorch-cli --locked --test bindings_example` | 3 passed (8-target inventory, exactly four tasks, existing describe fields with install enabled for all targets, per-target install plans, web-only install, combination subset isolation, R1 clean, fresh/stale lock and stale script digest) |
| Log contract matrix | `cargo test -p polyorch-cli --locked --test example_log_matrix` | 7 passed; `tests/golden/log-contract/bindings.json` covers all 64 binding action cells (8 targets x 8 standard verbs; install cells execute enabled actions; fake tool artifacts aligned for cargo `.so`/crate, uv wheel/sdist, dotnet nupkg, pnpm node/web artifacts) |
| Workspace fixtures | `python3 scripts/ci/validate-workspace-fixtures.py --self-test`; `python3 scripts/ci/validate-workspace-fixtures.py` | self-test includes H1 bindings mutations (custom action outputs/args, install requires, CMake prefix drift, combo need, legacy wrapper task, packaging metadata); check ok |
| Format/lint | `rustfmt --edition 2021 --check crates/polyorch-cli/tests/bindings_example.rs crates/polyorch-cli/tests/example_log_matrix.rs`; `cargo clippy --workspace --all-targets --locked -- -D warnings` | rc=0 |
| Governance gates | `bash scripts/check.sh --strict` | **ok=38 skip=0 optional_skip=0 fail=0** (2026-12-29) |
| Real example smoke | `POLYORCH_BIN=$PWD/target/debug/polyorch bash scripts/ci/test-examples-real.sh bindings --self-test` | PASS (missing tool BLOCKED, never PASS; bindings blocked policy) |
| Real example smoke (full) | `POLYORCH_BIN=$PWD/target/debug/polyorch bash scripts/ci/test-examples-real.sh bindings` | **119 PASS cells, 0 FAIL, 0 BLOCKED** (shared fresh workspace; repeated Rust build; locked clean/build; C/C++/Python/C#/Node/web tests/runs/packs; web bounded server smoke; per-target install + repeat + exact tree checks for all 8 prefixes; CMake managed modified/replace; custom wrong-slot/outside/traversal/symlink/missing-source fail-closed + unchanged-prefix checks; missing-source preflight leaves previous leaf; four combination tasks + repeat with exact prefix sets/trees; fresh-workspace install_python_csharp build-isolation; rust_core locked/frozen install; stale script digest reject/restore; parity) |
| H1 per-target install trees | `bindings_prefix_check` cells in `test-examples-real.sh bindings` | All 8 prefixes match the documented tree map: `cpp_util` SDK+metadata only; C/C++ prefixes contain common core runtime + their SDK; `rust_core` common + `.crate`; Python common + `.whl`/`.tar.gz` (no `.gitignore`); C# common + `.nupkg`; Node common + addon+`.tgz`; Web common + web tgz/static only (no node addon); no workspace absolute path/`.polyorch`/legacy `bindings_dist` leaks |
| H1 subset isolation | fresh-workspace `run task:install_python_csharp --json` | Only `cpp_util`/`rust_core`/`python_binding`/`csharp_binding` build dirs and `python_binding`/`csharp_binding` prefixes exist; C/C++/Node/Web build dirs and prefixes absent |
| Browser smoke | Local server on `127.0.0.1:4317` + Playwright MCP | Page loaded with 0 console errors after favicon 204 fix; filled `polyglot`/`150`, clicked Compute score; status `ok`, result `score=2966450979 abi=1` |

Real manual commands were also run successfully against `examples/bindings/`
during implementation: `cpp_util` build/test/pack/run; `rust_core`
build/test/run; `c_binding` and `cpp_binding` build/test/run/pack; Python,
C#, and Node binding build/test/run/pack; `web_ui` build/test/pack; C ABI
NULL/empty/clamp/UTF-8 parity values matched across languages. Under H1 every
target's `install` action is enabled: CMake targets use native managed install
at per-target prefixes; language targets use the custom JS action with exact
slot validation.

**H1 install semantics (current):** each target stages its own prefix under
`dist/install/bindings/<target>/`. CMake targets use D99 managed ledger/
transaction/`--replace`/confirmation per prefix. Custom targets are non-managed:
binding `args` selects the member, `POLYORCH_INSTALL_PREFIX` must equal the
exact configured slot, existing symlinked path components and missing sources
fail closed before leaf reset, then the leaf is reset and copied (binary
readFile/writeFile for Cargo's hardlinked `.so`; `.gitignore` never copied).
Validation failure leaves the previous leaf intact; a copy failure after reset
can leave the leaf partial/empty; existing leaf content is deleted without
confirmation; repeat install is idempotent. Combination tasks use configured
per-target prefixes; passing global `--prefix` to a combination task fails
closed before writes (N83). Prefixes are inspectable artifact staging trees,
not standalone ecosystem installers; C/C++ `.pc`/CMake config stay include-only
and loaders still use `POLYGLOT_CORE_LIB`/workspace resolution.

### Real smoke observation (honest)

The first full local `test-examples-real.sh bindings` invocation reported one
`python_binding:build` failure while all following Python test/run/pack cells
passed; the exact transient cause was not preserved by the script output. Two
subsequent full runs passed cleanly (36/36 before adding the locked Rust build
cell, then 37/37 with it and again after the UTF-8 label changed to a non-CJK
test string to satisfy C4; later 44/44 with distribution target smoke, then
54/54 after replacing it with the R12 task composition smoke). No repository
code was changed to hide the failure;
treat this as a local environment/packaging transient to watch in nightly or
repeat smoke runs.

## Negative Proofs (planted defect -> red -> restore -> green)

| # | Planted defect | Check | Red | Green |
|---|---|---|---|---|
| N63 | Set `polyorch.lock` `inputDigests.config` to zeros | `polyorch clean target:cpp_util --locked --json` | rc=2 `POLYORCH_LOCK_INPUT_DIGEST_MISMATCH` | restore -> rc=0 |
| N64 | Revert R1 clean-needs filter in `graph.rs` | `cargo test -p polyorch-core --locked graph::tests::clean_action_ignores_target_build_needs` | rc=101 test failed | restore -> rc=0 |
| N65 | Remove `rust_core` `needs = ["target:cpp_util#pack"]` | `cargo test -p polyorch-cli --locked --test bindings_example plan_dependency_order_and_clean_is_independent` | rc=101 test failed | restore -> rc=0 |
| N66 | Remove `rust-core/src/main.rs` CLI entry | `polyorch --manifest examples/bindings/polyorch.toml run target:rust_core --json` | rc=1 cargo build failed | restore -> rc=0 with parity line |
| N67 | Remove `web_ui` `needs = ["target:node_binding#build"]` | `bindings_example` plan test | rc=101 test failed | restore -> rc=0 |
| N68 | Change `polyglot_core_score` formula (+1) | `polyorch test target:rust_core --json` | rc=1 unit test failed | restore -> rc=0 (4 passed) |
| N69 | Remove integer check in `web/server.mjs` raw validation | `(cd examples/bindings/web && node test/web.test.mjs)` | rc=1 actual 500 vs expected 400 | restore -> rc=0 |
| N70 | Change UI error path to set status `ok` | `(cd examples/bindings/web && node scripts/build-web.mjs && node test/ui.test.mjs)` | rc=1 actual `ok` vs `bad input` | restore + rebuild -> rc=0 |
| N71 | Remove binding SDK license install from `bindings/c/CMakeLists.txt` | `polyorch pack target:c_binding --json` | rc=1 `POLYORCH_ADAPTER_CMAKE_SDK_INCOMPLETE` | restore + lock restore -> rc=0 success |
| N72 | Change C# `expectedDefault` to 2966450978 | `polyorch run target:csharp_binding --json` | rc=1 `assertion failed` | restore -> rc=0 parity line |
| N73 | Remove `task:install_csharp_binding` from `install_python_csharp` needs (R12 historical) | `python3 scripts/ci/validate-workspace-fixtures.py` | rc=1 `task install_python_csharp missing needs` | restore -> rc=0 |
| N74 | Remove `[targets.python_binding.actions.install]` custom action binding | `polyorch describe target:python_binding --json`; `cargo test -p polyorch-cli --locked --test bindings_example list_describe_targets_and_action_reasons -- --exact` | describe `install.enabled=false` reason `adapter does not support verb install`; cargo test rc=101 | restore -> describe `install.enabled=true`; test rc=0 |
| N75 | Remove `requires = ["pack"]` from `python_binding` install binding | `polyorch plan target:python_binding#install --json`; `cargo test ... plan_dependency_order_and_clean_is_independent -- --exact` | plan lacks `target:python_binding#pack`; cargo test rc=101 | restore -> plan includes pack; test rc=0 |
| N76 | Remove `target:python_binding#install` from `install_python_csharp` needs | `python3 scripts/ci/validate-workspace-fixtures.py`; `bindings_example` plan test | fixture rc=1 `task install_python_csharp needs mismatch`; test rc=101 | restore -> fixture rc=0; test rc=0 |
| N77 | Install `python_binding` with `--prefix dist/install/bindings/cpp_util` (wrong slot inside shared root) | `polyorch install target:python_binding --prefix dist/install/bindings/cpp_util --json` | rc=1 `prefix must equal configured target slot`; cpp_util prefix hash unchanged | restore/default install -> rc=0 |
| N78 | Install `python_binding` with `--prefix dist/install/outside` and `--prefix dist/install/bindings/../python_binding` | `polyorch install target:python_binding --prefix ... --json` | outside rc=1 exact-slot guard, dir absent; traversal rc=2, dir absent | restore -> default install rc=0 |
| N79 | Replace `dist/install/bindings/python_binding` with symlink to `cpp_util` | `polyorch install target:python_binding --json` | rc=1 `symlinked prefix component`; cpp_util prefix hash unchanged | remove symlink -> install rc=0 |
| N80 | Append comment to `packaging/install_member.js` | `polyorch clean target:cpp_util --locked --json` | rc=2 `POLYORCH_LOCK_INPUT_DIGEST_MISMATCH` | restore script -> rc=0 |
| N81 | Remove `[targets.cpp_util.actions.install]` prefix line | `polyorch describe target:cpp_util --json`; `bindings_example` describe test | describe `install.enabled=false` reason `install prefix is not configured...`; test rc=101 | restore -> describe enabled true; test rc=0 |
| N82 | Move required source `LICENSE` away before repeated `python_binding` install | `polyorch install target:python_binding --json` (with existing prefix snapshot) | rc=1 `No such file or directory`; python prefix hash unchanged | restore -> install rc=0 |
| N83 | Pass wrong shared `--prefix dist/install/bindings/python_binding` to `install/run task:install_all` | `polyorch install task:install_all --prefix dist/install/bindings/python_binding --json`; `run task:install_all ...` | rc=1 `POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED` before any tasks (tasks=0), no writes/cross-target overwrite | default `run task:install_all` -> rc=0 (smoke cells) |

## Honest Limits

- Platform scope remains Linux x64 (`.so` lookup, Pixi `linux-64`); loaders have
  environment overrides (`POLYGLOT_CORE_LIB`, `POLYGLOT_NODE_ADDON`,
  `NODE_INCLUDE_DIR`, `POLYGLOT_WEB_ADDRESS_FILE`).
- C# offline example has no NuGet test framework package: `run` executes the
  self-checking assertions; `dotnet test` is standard adapter build/verb
  coverage only. Fresh-copy C# `--locked` is not part of the smoke.
- Browser automation default is server/API and compiled-bundle controller tests;
  real-browser smoke was verified manually via Playwright MCP, not a CI gate.
  Automated browser CI would require a separately approved Playwright/browser
  dependency.
- Node 26 `module.stripTypeScriptTypes` is experimental; the example uses only
  erasable TypeScript and is pinned by `pixi.lock`; fallback to a `typescript`
  devDependency requires a new ruling.
- Long-running `run target:web_ui` is documented for manual use; automated
  smoke starts a bounded child on an ephemeral port and kills it.
- H1 install boundaries: CMake targets use per-target D99 managed install;
  language targets use custom JS install actions outside the ledger (no
  ledger/whole-tree rollback/`--replace`/foreign-prefix confirmation; leaf
  reset is destructive and a failure after reset can leave the prefix partial/
  empty). Custom prefix must equal the exact configured target slot; combination
  tasks use configured prefixes and reject a wrong global `--prefix` before
  writes. No automatic uninstall/GC; `clean` remains build-only and R1 keeps it
  independent of target build prerequisites.
- TUI/describe use existing fields only; no prefix/managed/custom marker is
  displayed there (documented in config/README/logs). Tasks remain `task.run`
  only and are the four thin group aliases.
- Installed prefixes are inspectable artifact staging trees, not standalone
  ecosystem installers: C/C++ `.pc`/CMake config stay include-only; loaders do
  not automatically search installed `lib/` (use `POLYGLOT_CORE_LIB`/workspace
  resolution). `web_ui` installs web-only artifacts; node binding installs
  separately.
- Lock `scripts` digest covers `packaging/install_member.js` content changes
  (N80), but existing lockfile behavior hashes a missing script as empty bytes;
  lock freshness is not a separate file-existence check.
- Locked/frozen custom install was verified on `rust_core` (`--locked` and
  `--frozen`). `install target:python_binding --locked` hits pre-existing Python
  adapter behavior (`uv build --locked` unsupported by uv) during the `pack`
  prerequisite; the Python pack locked/frozen path is outside H1 scope and is
  not claimed here.

## Follow-Up Dist-Structure Implementation (Rulings 1-12; 2026-12-29)

All 12 post-H1 dist-structure rulings were implemented locally without
commit/push/release/remote-CI claims. See
`docs/plans/bindings-example/PLAN.md` Follow-Up Adjudication Ledger.

- **Staging/release split (1B, 10A):** staging stays flat
  `dist/install/bindings/<target>/` with stable target ids; member installer
  derives platform from `task.platform` and version from `rust-core/Cargo.toml`.
  `examples/bindings/packaging/build_release.py` builds/verifies
  `dist/release/bindings/<platform>/<version>/` with canonical
  platform/version paths. The optional monolithic archive was intentionally not
  generated.
- **Lean staging (2C, 9A):** only `c_binding`/`cpp_binding` SDK staging carry
  the core runtime (`include/polyglot_core.h`, `libpolyglot_core.so{,.1}`,
  `polyglot_core.pc`, CMake configs); `cpp_util` is core-free; custom/language/
  web/rust staging carry member artifacts + applicable licenses only, no
  `metadata/members.json`, no core/addon copies. `web_ui` staging carries
  complete static `index.html`/`app.css`/`app.js`/`package.json` + `server.mjs`
  (no source `.tgz`).
- **C/C++ SDK contract (3B):** discoverable `polyglot_c_binding`,
  `polyglot_cpp_binding`, `polyglot_bindings`, `cpp_util` CMake configs +
  ConfigVersion files; exported targets link `polyglot_core::polyglot_core`;
  SONAME `libpolyglot_core.so.1` with `.so`/`.so.1` installs and `$ORIGIN`
  RUNPATH via `examples/bindings/packaging/elf_rpath.py`; pkg-config names
  `polyglot_c`/`polyglot_cpp` with `Requires: polyglot_core`.
- **Metadata/licenses (4A):** `sdk-manifest.json` is CMake-only; per-target and
  transitive licenses installed (`LICENSE`, `rust-core.LICENSE`,
  `cpp-util.LICENSE` as applicable); release manifest/checksums/SBOM/licenses
  generated only after final packages.
- **Binary hygiene (5A):** installed core/addon binaries are stripped in
  release profile, relative `$ORIGIN` RUNPATH, no absolute workspace RPATH;
  real smoke scans ELF/Node/archive contents for workspace paths and
  `.polyorch` leaks; C# builds deterministic without debug symbols.
- **Dedicated cleanup (6/7/8 C-dedicated):** top-level `clean-staging-root`
  command owns only known legacy entries (`bindings`, `cpp-util`, root
  `include`/`lib`/`share`/`metadata`) under `dist/install/bindings`; current
  target prefixes preserved; unknown/foreign or symlink entries fail closed with
  no deletion; ordinary target install fails closed via product preflight
  (`POLYORCH_USAGE_STAGING_LEGACY_LAYOUT`) and installer/CMake guards; non-TTY/
  `--json`/CI requires `--clear-stale-dist` (otherwise exit 2 diagnostic);
  TTY prompt defaults `[y/N]` No; TUI `staging.clean` (`S`) modal defaults
  cancel on Enter/N/Esc; `--dry-run` previews; `--locked`/`--frozen` refuse;
  `clean` remains build-tree only.
- **Describe/TUI metadata (11A):** additive optional `prefix`, `installMode`
  (`managed`/`custom`), `destructiveReset` on install action rows; schema/
  golden/docs/TUI Details updated; existing fields unchanged.
- **Per-ecosystem release (12A):** Python platform wheel
  (`py3-none-linux_x86_64`, bundled `.libs/libpolyglot_core.so`, updated
  RECORD) + sdist; C# `.nupkg` with `runtimes/linux-x64/native/
  libpolyglot_core.so`; Node tarball with
  `package/prebuilds/linux-x64/{polyglot_core.node,libpolyglot_core.so.1}`;
  Rust crate consumable with released `cpp_util` SDK via
  `POLYORCH_CPP_UTIL_SDK`; Web static+`server.mjs`+bundled Node bridge;
  consumable C/C++ SDK prefixes; `manifest.json`, `checksums.sha256`,
  `sbom.cdx.json`, bundled licenses.

### Verification (local, 2026-12-29)

| Check | Result |
|---|---|
| `cargo test --workspace --locked` | PASS; all workspace tests green (including `bindings_example`, `staging_cleanup`, `example_log_matrix`, TUI/PTY tests) |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | PASS |
| `python3 scripts/ci/validate-workspace-fixtures.py --self-test` | PASS (including bindings mutation set) |
| `python3 scripts/ci/validate-workspace-fixtures.py` | PASS |
| `python3 examples/bindings/packaging/build_release.py --self-test` | PASS (package-content mutations: wheel/nupkg/web, manifest/checksum tamper) |
| `bash scripts/ci/test-examples-real.sh bindings` | PASS 136, FAIL 0, BLOCKED 0 (fresh workspace; includes SDK CMake/pkg-config consumers, web staging server, release build/verify + Python/C#/Node/Rust/Web consumers, cleanup cells) |
| `bash scripts/check.sh --strict` | PASS ok=38, fail=0 |

### Negative Proofs N84-N109 (planted defect -> red -> restore -> green)

| # | Planted defect / check | Observed red | Restored green |
|---|---|---|---|
| N84 | Remove `manifest.json` from release copy; `build_release.py --verify` | rc=1 `missing release manifest` | clean copy verify rc=0 |
| N85 | Remove `c_binding/lib/libpolyglot_core.so`, run `bindings_prefix_check c_binding`; also remove staged core before release build | prefix check FAIL `missing lib/libpolyglot_core.so`; release build rc=1 `missing patched core library in staging` | restore -> PASS / build rc=0 |
| N86 | Add `python_binding/lib/libpolyglot_core.so`, run `bindings_prefix_check python_binding` | FAIL `unexpectedly contains lib/libpolyglot_core.so` | remove -> PASS |
| N87 | Rename `polyglot_c_bindingConfig.cmake` in release copy, configure CMake consumer | `cmake -S . -B build` rc=1 configuring incomplete | restore -> consumer builds |
| N88 | Remove `INTERFACE_LINK_LIBRARIES polyglot_core::polyglot_core` from config, build consumer | `cmake --build` rc=2 link failure | restore -> builds/runs |
| N89 | Remove `polyglot_c_bindingConfigVersion.cmake` (configure fails); change pc `Name:` -> validator self-test catches | rc=1 configure fail; validator self-test reports mutation caught | restore -> green |
| N90 | Reintroduce `packaging/members.json` -> validator self-test mutation | self-test catches `members.json must be removed` | restore -> validator PASS |
| N91 | Remove `node_binding/share/licenses/LICENSE` -> prefix check; remove release `licenses/LICENSE` -> release verify | prefix FAIL `missing license`; verify rc=1 `release missing license LICENSE` | restore -> PASS / rc=0 |
| N92/N109 | Mutate release sdist bytes after manifest/checksum | verify rc=1 `manifest digest mismatch` | restore/rebuild -> verify rc=0 |
| N93 | Plant workspace absolute path file in `rust_core` staging -> prefix check | FAIL `workspace absolute path leaked` | remove -> PASS |
| N94 | Unknown/foreign entry under staging root -> cleanup command/tests | `staging_cleanup` test and real smoke refuse with `POLYORCH_USAGE_STAGING_CLEAN_REFUSED`, no deletion | remove entry -> cleanup/dry-run green |
| N95 | TTY cleanup prompt receives Enter (default No); then `yes` | `staging_cleanup` PTY test: rc!=0 no deletion; yes rc=0 deletes only legacy | clean workspace -> PASS |
| N96 | Non-TTY/`--json` cleanup without flag | rc=2 `POLYORCH_USAGE_STAGING_CLEAN_CONFIRMATION_REQUIRED`, no deletion | flag -> rc=0 |
| N97 | TUI clean-staging modal Enter/default | unit test asserts Enter cancels, status cancelled, no delete path invoked | confirm path test green |
| N98 | Cleanup with `--locked`/`--frozen` | test/command refuse `POLYORCH_USAGE_STAGING_CLEAN_REFUSED`, no deletion | without flag -> green |
| N99 | `--clear-stale-dist` cleanup with legacy + current prefixes + unknown absent | deletes only legacy; keeps current target prefixes | clean -> green |
| N100 | Remove `web_ui/.../static/index.html` (prefix fail); add source `.tgz` (prefix fail) | FAIL missing static / unexpectedly contains tgz | restore -> PASS |
| N101 | Change custom action output outside target slot -> validator self-test; staging paths surveyed by real smoke | self-test catches; real smoke keeps 8 flat prefixes | restore -> PASS |
| N102 | Hardcode platform in `install_member.js` -> validator self-test | self-test catches `hardcodes linux-x64` | restore -> PASS |
| N103 | Remove `installMode` from describe rows -> `bindings_example` describe test | cargo test rc=101 assertion failed | restore -> PASS |
| N104 | Remove TUI Details install prefix line -> TUI unit test | cargo test rc=101 assertion failed | restore -> PASS |
| N105 | Remove bundled core from wheel -> release verify/self-test | rc=1 `Python wheel missing bundled core library` | restore -> rc=0 |
| N106 | Remove nupkg `runtimes/.../native` -> release verify/self-test | rc=1 `C# nupkg missing RID native core` | restore -> rc=0 |
| N107 | Remove Node tarball prebuild native -> release verify/self-test | rc=1 `Node tarball missing prebuilt addon` / `Node tarball missing native core` | restore -> rc=0 |
| N108 | Remove Web `static/index.html` -> release verify/self-test | rc=1 `web release package missing static/index.html` | restore -> rc=0 |
| N109 | Corrupt release manifest/checksum/license or mutate artifact | rc=1 `manifest digest mismatch` / `checksum mismatch` / `release missing license LICENSE` | restore/rebuild -> verify rc=0 |

### Follow-Up Honest Limits (supersedes H1 staging/describe bullets above)

- Staging prefixes remain inspectable staging trees; only C/C++ SDK prefixes are
  directly consumable via CMake/pkg-config. Final publishable packaging lives in
  the release aggregate layer; release packages were locally built/verified and
  consumer-smoked, not uploaded to any registry.
- Release verifier checks package contents/manifest/checksums/SBOM/licenses;
  Python wheel tag is `linux_x86_64` derived from `linux-x64`, and C#/Node
  packages are platform-specific. Cross-platform release builds remain outside
  Linux x64 scope.
- CLI/TUI cleanup scope is legacy layout only and refuses unknown/foreign or
  symlinked entries; it is not a general dist garbage collector. TUI cleanup
  confirmation runs synchronously after explicit confirmation; CLI interactive
  flow is PTY-tested for default-No and yes.
- No optional monolithic release archive was produced.
