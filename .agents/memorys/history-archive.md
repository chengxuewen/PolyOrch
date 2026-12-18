# PolyOrch History Archive

> On-demand. Verbatim archive of the pre-2026-12-18 `status.md` content moved during the
> agent-governance port (append-only archive exception; no history was deleted).

---

# PolyOrch — Status

> Loaded into `instructions[]` on every turn. Keep it short — detail belongs in `decisions.md` / `pitfalls.md`.

## Project

| Field | Value |
|---|---|
| Name | PolyOrch |
| Path | `DEVSYS/PolyOrch` |
| Domain | Polyglot monorepo build orchestration |
| Brand / CLI | `PolyOrch` / `polyorch` |
| Official acronym | **PBOS** (Polyglot Build Orchestration System) |
| Stack | PolyOrch itself: **CMake helper surface** (D16 + D3 amendment 2026-09-23: the Lua/Xmake-addon form is retired, not deferred). Environment: Pixi. xmake = reference corpus + package-management source (vcpkg · Conan via Xrepo, not bridges) |
| Vendored deps | 58 Xmake agent skills (Apache-2.0, pinned commit `ef67caa`) -- retired from the loader to `docs/reference/xmake-skills/` on 2026-10-08 (D31), C5-verified there. See `XMAKE-ATTRIBUTION.md` |
| Language policy | **English for all artifacts.** Chinese only for AI chat and plan docs under `.omo/` — see C4 |
| Git | `main`; docs-first history superseded -- `cmake/`, `tests/`, `examples/`, `docs/` all carry committed substance since 2026-09-21 |

> Working-copy location is intentionally not stated in this file (C6); see D10 and the git-excluded plan zone.

## Phase

**Design landed; implementation in force** (the old `P2` label carried no defined scale repo-wide and is retired -- phase is stated by fact, not code). Whitepaper v1.0, 12 verified project profiles, the architecture design baseline (`docs/architecture.md`), and the module reference (`docs/modules/`) are in place. A CMake helper surface has landed in-tree (`cmake/`, `scripts/`, `tests/`, `examples/`); the D3 product form was amended 2026-09-23 (option a): the addon form is retired; the CMake surface IS the product.

## Modules

| Module | What |
|---|---|
| `cmake/PolyOrchRustHelpers.cmake` (T-H10, 2026-10-14) | the rust aggregate is STRICTLY opt-in (exists only when PolyOrch_RUST_AGGREGATE_NAME is set; no default-named button in host trees) + FOLDER pinned at creation (first-writer; later calls never move it); t-rust-agg-optin pins both | cmr 3.25, self-guarded sentinel `PolyOrch::PolyOrch` carrying INTERFACE_POLYORCH_CMAKE_DIR/VERSION, 9/9 module include list, first-wins STATUS skip; prerequisites documented (ancestor CXX identity; version gate = command existence) |
| `cmake/PolyOrchPythonHelpers.cmake` | the python face (D32): setup (three-tier discovery, tier-a knob WINS; NO_CACHE pre-set footgun fixed in contact) + run (`<t>-run` buttons, `-E env` injection, caller-key prefix helper, FOLDER via the rust idiom, debugpy label = prefixed handle) + debugpy rows (7-field spec NAME|INTERP|SCRIPT|CWD|ARGS|ENVS|JUST_MY_CODE -- the 7th field: OFF renders "justMyCode": false for library stepping, unset keeps the default-true row byte-unchanged) + gate-gated spec registration into the shared region; D35 IDE source mount on run buttons (*.py recursive glob minus venv/.venv/env/build/site-packages/__pycache__/dot-dirs + pyproject/setup/requirements existence-gated; WORKING_DIRECTORY-root or caller-dir; NO_SOURCES + PolyOrch_PYTHON_SOURCES_PLAIN; case t-python-sources); test/wheel/import verbs deferred pending corpus; D38 run() JUST_MY_CODE 7th spec field (OFF renders "justMyCode": false; unset/ON and legacy rows byte-unchanged) |
| `cmake/PolyOrchVSCodeDebugHelpers.cmake` | shared `.vscode` managed-region machinery (D32 T1; D41): single writer, FOUR faces (rust/node/python/NATIVE) merge into ONE launch region; the native face lives here (polyorch_native_debug, self-target task rows, registration-time path chain); knob family PolyOrch_VSCODE_DEBUG_{ALL,RUST,NODE,PYTHON,NATIVE}, ALL boolean forces via OR_CONDITION cache-FORCE; legacy-marker migration proven live |
| `cmake/PolyOrchPixiHelpers.cmake` | single pixi module (~1500 lines, D12): find / tool_ensure / tool_install / install / env_target / env_paths / activate_script / scripts_install / setup / report / bootstrap + manifest-mutating actions |
| `cmake/PolyOrchOptionHelpers.cmake` | `polyorch_option` full octk semantics (D41: DEPENDS/EMIT_IF/OR_CONDITION/SET/SET_NEGATE/VERIFY + expression evaluator + INPUT_ overrides; the OR_CONDITION cache-FORCE pins display=effect) |
| `cmake/PolyOrchFindRust.cmake` | rust toolchain layer (D16 split): setup(FROM system\|pixi) + EXECUTABLE injection, WP3 parity surface (rustup proxy tell + enumeration, `PolyOrch_RUST_TOOLCHAIN` knob with `rustup show` host expansion, `polyorch_rust_version_ok` + `PolyOrch_RUST_MIN_VERSION` floor, `PolyOrchRust::{Rustc,Cargo}` imported handles, `_polyorch_rust_derive_target` seam), triple families, artifact naming (WP5 `TARGET` = .cargo-target/<tup>/ cross nesting), native-static-libs probe on the EFFECTIVE triple, cargo command wrapper (PATH + host-env isolation, PIT-14; WP5 strip-before-forward ordering contract); WP4 pure staging helpers (`_polyorch_rust_copy_plan` `TARGET`/`PROFILE` extension incl. gnullvm deps/, `_polyorch_rust_sanitized_out_dir`); WP5/WP5b pure env builders (`_polyorch_rust_triple_env_form`, `_polyorch_rust_forward_env` cc-rs trio + Apple block, `_polyorch_rust_linker_plan` linker/runner conditions); setup CONSUMES `PolyOrch_RUST_CARGO_TARGET` (derive chain + pre-discovery family gate + host-equal normalization); WP7 tool layer: `polyorch_rust_tool_bootstrap` (discovery-first, ALLOW_INSTALL+lock-compare gated deferred cargo-install rule via the command wrapper, `<TOOL>_TOOL` FILEPATH cache, script-mode rule guard) + pure `_polyorch_rust_tool_version_check` + `_polyorch_rust_cxx_version_required` (cargo-tree probe) |
| `cmake/PolyOrchRustHelpers.cmake` | rust build-graph API (R3 LIB kind 2026-10-15, v0.3.0, D42: cargo `--lib` rlib lane -- artifact `lib<crate>.rlib` platform-invariant (rustc output.rs filename_for_input Rlib arm hardcodes it, no target branch), handle INTERFACE IMPORTED GLOBAL + POLYORCH_RUST_LIB on handle+mediator, opt-out of the location cluster/finalize/staging/install (run/install FATAL on the kind), default-kinds accepted set keeps bin|static|shared (LIB opt-in-only); pinned t-rust-libplan + t-rust-lib e2e, MC-excluded family list joined) (D40 EXAMPLE kind 2026-10-12: `--example` argv, <profile>/examples/ artifact dir, RUNTIME staging, metadata example rows; version floor now 0.2.0) (D13/D14): build / import(metadata) / (D13/D14): build / import(metadata) / 4 setters / test / run / clean / install(+export stub), mediator + property carrier, FOLDER, collision guard (PIT-13); IDE source mount (MANIFEST required, NO_SOURCES opts out; authoritative list from cargo metadata src_path + mod globs + manifest/lockfile, cached per manifest -- PIT-26 warm-reconfigure deref leg); WP4 MC profile genex (corr:762/772) + deferred finalize: late per-CFG `IMPORTED_LOCATION(_<CFG>)`/`IMPORTED_IMPLIB(_<CFG>)`, output-dir staging copies, corr:2313 property init (D17); WP5 cross routing: `--target` genex, UNSTAMPED cross mediators, hostbuild late layer, cc-rs dual-trio env, `polyorch_rust_set_hostbuild`; WP5b linker plane assembly (`_polyorch_rust_linker_entries`: explicit/cache knob > wrapper file > default cc/c++ pick, RUNNER forwarding, run() emulator prefix) + `polyorch_rust_link_libraries` (staticlib -> interface, target -> -L/-l genex); WP6 parity cluster: `polyorch_rust_package_version` (+ pure `_polyorch_rust_metadata_package_version`; `POLYORCH_RUST_PKG_<name>_VERSION` cache), import-time global defaults (`PolyOrch_RUST_ALL_FEATURES`/`NO_DEFAULT_FEATURES`/`CARGO_FLAGS`/`VERBOSE`/`NO_USES_TERMINAL`, corr:690-700 shape, property-seeded so the guarded genex chain is unchanged), default kind pair (`PolyOrch_RUST_DEFAULT_KINDS`, kind-less dispatch to `-static`/`-shared`/`-exe` handles), USES_TERMINAL default on cargo rules via `_polyorch_rust_uterm`; WP8 install surface: `_polyorch_rust_install_plan` pure row planner (destinations x permissions x component x configurations x stub-entry rows, table-locked), `polyorch_rust_install` keyword expansion `RUNTIME_/ARCHIVE_/LIBRARY_DESTINATION` + flat `PERMISSIONS` + `COMPONENT` (extension, no upstream mechanism) + `CONFIGURATIONS` gating + `PUBLIC_HEADER` (flat include/ sidecar + stub `INTERFACE_INCLUDE_DIRECTORIES` line), generated `<export>Config.cmake` find_package wrapper beside the replay stub (`PACKAGE_PREFIX_DIR` set inside it but swallowed by CMake at the find_package boundary, measured 4.4.3 -- the `include()` is the load-bearing line); MC/per-CONFIG stub staging seam-documented; WP7 tool clusters: `polyorch_rust_cxxbridge` (generated-tree layout, builtin-header + per-file rules via pure `_polyorch_rust_cxxbridge_cmd`, pair link edges, REGEN_TARGET, touch-rerun DEPENDS) + `polyorch_rust_cbindgen` (dual signature per pin, bare `-E env TARGET/CARGO/RUSTC` rule via pure `_polyorch_rust_cbindgen_cmd`, DEPFILE rerun, regen targets + mediator edge) + `POLYORCH_RUST_MANIFEST` handle stamp in build(); WP11 VSCode debug surface: run() registers a CodeLLDB launch + build-task pair per run target, end-of-configure DEFER generator writes managed regions into <root>/.vscode (create / replace / .polyorch-new fallback, idempotent; MC rows expanded from the stamped POLYORCH_RUST_TARGET_DIR since the eager location carries genex); gate PolyOrch_RUST_VSCODE_DEBUG default OFF, examples opt in; test-debugging delegated to rust-analyzer (D23 ruling 1A); D23-C shadow RETIRED (D24, e498f8a: tree buttons are extension-side only -- cmake-tools provider chain is version-gated and workspace-global; launch.json+tasks stays the debug surface; README carries the cross-IDE manual table); settings.json region retired with the shadow (D24) |
| `cmake/PolyOrchNodeHelpers.cmake` | the node/npm bridge (D29): setup (three-tier node discovery + corepack-vs-npm dispatch, precise half-missing STATUS), import (workspaces-glob expansion, A1 sanitize '@org/pkg'->'org-pkg', workspace:* dependency edges, per-member -build mediators with the two-row PM command table npm -w / pnpm --filter), build (standalone single-package form), test (scripts.test existence gate, loud absence), run (one-shot SCRIPT verbs); dist/ convention + main->module->exports["."] entry order; PolyOrch_NODE_TARGET_PREFIX + node-flavored caller key; D33 debug plane: gate-first polyorch_node_debug (package-entry launch, RUNTIME pinned at registration, 7-field spec, js-debug rows into the shared 3-source launch region, node-only _ext never names CodeLLDB), FOLDER at the four creation sites, CMP0077-safe option placement (after the module cmr, deviation from the python/rust file-top gates -- measured OLD-wipe); D35 IDE source mount: _polyorch_node_mount_sources at the four creation sites (js-family glob minus node_modules/dist/build/dot-dirs + package.json + lockfiles; HEADER_FILE_ONLY + PolyOrch_NODE_SOURCES_PLAIN escape; NO_SOURCES on build(); case t-node-sources + fixture node-ide-sources); D37 spec 8th field (build mediator: sourceMaps + preLaunchTask + tasks rows) + PIT-62 rule-env PATH wrapping + PIT-63 outFiles default = generated js |
| `cmake/PolyOrchExampleRunHelpers.cmake` (v0.2.2, adjudication 17; GUI inline-quoting repair R1c) | native-lane run button `polyorch_example_run(TARGET <exe> [ARGS] [GUI] [FOLDER] [WORKING_DIRECTORY])` -> `<t>-run`; GUI flavor carries the T-H9 display-probe chain -- the probe is written INLINE in COMMAND (the `set(_cmd ... "${probe}")` + `COMMAND ${_cmd}` two-step split the ';'-joined probe at every ';' into 6 sh -c argv fragments, rc=2 syntax error; found by the first host consumer's live E801 run -- text-marker legs are blind to it, every fragment keeps its markers); WORKING_DIRECTORY rides the NATIVE add_custom_target kwarg (house idiom of the python/node/rust run faces -- the `-E chdir` wrap stays the rust wasm-serve exception with its dir-creating reason); USES_TERMINAL on BOTH flavors; NO add_dependencies deliberately (build edges are per-site; the host re-adds its own -- do not wire one here); pinned by t-example-run (Makefiles cd prefix + GUI chdir-ahead-of-env ordering + no-WDIR regression + ninja child pool = console on all four edges + pin 7 LIVE exec of both GUI buttons under cleared DISPLAY/WAYLAND vars: rc=0 always, fallback-announcement assert on X-socket hosts, honest note elsewhere; negative-proven against the reverted two-step) |
| `scripts/` | activation trio `pixi.sh` / `pixi.bat` / `pixi.ps1`; installed beside `.pixi/` via `COPY_SCRIPTS` |
| | `examples/` | pixi trio (bootstrap/configure/workspace, remote buttons) + pixi-env-run; system-route rust examples FUSED into the host graph since WP12 (WP14 flagship `rust-bindings` + WP15 `rust-cpp-lib` (Rust wraps an EXISTING C++ library: CMake-built lib, cxx-bound shim, link_libraries into the cargo link) as the fifth/sixth/seventh fused examples -- WP16 PyO3: `rust-pyext` (abi3 cdylib, interpreter resolution, LANGUAGE_PRODUCT python install rename); WP17 napi-rs: `rust-nodejs` (N-API stable ABI = plain cargo cdylib, zero node build deps, LANGUAGE_PRODUCT node rename, demo via system-or-pixi node); WP18 wasm-pack: `rust-wasm` (wasm-bindgen crate, pkg/ npm deliverable in bundler+nodejs flavors, --mode no-install + --dev for restricted egress, wasm32/wasm-pack/bindgen-pair/wasm-opt prerequisites STATUS-degraded, demo via pixi node): spine crate with cxx bridge + extern-C surface, first real C++ executable consumer, install(EXPORT)->find_package chain, clean+package_version exposure) (rust-basic/import/link-c/profile-features -- real verb targets per example, `PolyOrch_RUST_AGGREGATE_NAME` + `PolyOrch_RUST_TARGET_PREFIX` per-subtree, literal directory-name grammar with the fused-tree namespace (D28): handles `polyorch-<dir>-<handle>-<verb>`, aggregates `polyorch-<dir>-all` (per-subtree prefix applies to all fused examples incl. the D29 node-web 9th entry; the `-all` aggregate itself is rust-only machinery -- node/python faces carry verb targets without it; standalone keeps bare `<dir>-...` names; caller-project override `<HOST>_POLYORCH_TARGET_PREFIX` for multi-checkout hosts; the node face carries its own PolyOrch_NODE_TARGET_PREFIX knob set symmetrically by the same loop), STATUS degrade without cargo; node-web degrades without node+pm; python-basic = 10th fused entry (D32: greet-run + debugpy opt-in, real-interpreter legs); node-basic = 11th fused entry (D34: the SOURCE-level js-debug carrier -- package main -> src/index.js so the launch program IS the source, no build/maps; twin fixture tests/fixtures/node-basic + t-node-basic polarity case + t-node-basic-launch real --inspect-brk e2e leg (port 0, stderr announcement -- DevToolsActivePort not written by node 26, measured)); debug-depth round (2026-10-10): node-basic + node-ts-basic carry multi-file src with vendored `file:` libs (JS: vendorlib breakpoints bind at the vendor realpath via the npm symlink, no maps; TS: prebuilt dist + committed sibling map, the default outFiles covers it); python-basic became a greet package whose debugpy row ships JUST_MY_CODE OFF (stdlib json.dumps stepping); node-web's hello-ts row carries cross-package OUTFILES; examples/README.md gained the F5 breakpoint tours; remote buttons kept for pixi routes (`rust-import-pixi`/`rust-link-c-pixi`, env isolation) + `rust-install-export` + `rust-cross` (button grammar unified to directory names, 2026-09-30) | |
| `tests/` | `run.sh` driver + CTest registration; 94 `cmake -P` cases (65 through the WP9 test-parity audit; the python/node/debug-depth rounds carried the rest); shared marker contract incl. `# requires: <cap>` capability gates (cases/_requires.cmake; `system-rust` probes PATH + `~/.cargo/bin` since WP2, aligning the parent gate with the driver-composed child PATH), contract-SKIP veto and driver tripwires (D15) |

## Verification

| Check | Command | Result |
|---|---|---|
| opencode config parses | `python3 -m json.tool .opencode/opencode.json > /dev/null` | pass (2026-10-08, doc-audit re-stamp) |
| no domain leakage into toolchain | `grep -rliE ... .agents/rules .agents/skills .opencode .gitignore` (drop `.omo` -- it is the git-excluded Chinese plan zone; a 2026-09-20 verdict doc legitimately mentions the old domain there) | empty on the committed surface (2026-10-08) |
| brand / naming layering | see `conventions.md` C1 | pass (2026-10-08) |
| canonical taglines byte-exact | see `conventions.md` C2 | pass (2026-10-08) |
| docs cross-links resolve | see `conventions.md` C3 | pass (2026-10-08) |
| derived-doc set classified | see `conventions.md` C2 | pass (2026-10-08 -- root set now FOUR anchors incl. tutorials.md; the C2 check also got teeth the same day: its trailing unconditional `echo PASS` used to swallow the python exit code) |
| English-only artifacts | see `conventions.md` C4 | pass (2026-10-08 -- with the trigger-phrase allowance of 84fc093) |
| vendored Xmake skills unmodified | see `conventions.md` C5 | pass (2026-10-08) |
| design-doc separation (no cross-naming) | see `conventions.md` C6 | pass (2026-10-08) |
| cmake unit suite | `bash tests/run.sh` | pass=44 fail=0 skip=21 (21 e2e driver-gated) offline; **65 pass / 0 fail / 0 skip** with `POLYORCH_TEST_E2E=1` -- skip-free first time: the two WP7 tool legs EXECUTE on the installed live tools (2026-09-22); (2026-09-22, WP9 test-parity audit: 9 new command-layer e2e cases closing the reference-suite gaps -- +`t-rust-features` (genex-delivered FEATURES + compile-breakage default both ways), +`t-rust-rustflags` (plain/key="value"/$<CONFIG>-genex cfgs + global-scope dep that cannot compile without the flag + flags-off negative), +`t-rust-cargoflags` (genex flag compiled a feature-gated crate + `--timings` file in the tree), +`t-rust-envvars` (build.rs panic-on-missing + baked run values: literal/genex-valued/version-token), +`t-rust-customprofiles` (4 profile spellings x dir+debug_assertions marker; dev->debug normalization leg), +`t-rust-multitarget` (one package -> 3 handles, distinct paths, two bins run through one C archive; MC-excluded), +`t-rust-gensource` (PREBUILD ordering physical + regen-on-change via artifact-delete), +`t-rust-configdisc` (offline inversion: .cargo/config.toml [build]rustflags+[env] consumed at COMPILE time through the rule's cwd+manifest combo), +`t-rust-nostd` (feasibility form: #![no_std]+panic_handler staticlib builds through the wrapper, C consumer archives -- panic=abort profiles measured necessary, documented at fixture); product fixes this audit produced: GENEX_EVAL wrappers on the five deferred build-input property reads (nested genex in property values expanded LITERALLY into cargo argv before -- corr:702-727 shape restored) and the dev->debug profile-dir normalization closing the WP4 OPEN row; ledger gains the 22-row WP9 fidelity-audit reconciliation); (2026-09-22, WP7: +`t-rust-toolplan` -- version lock-compare tables + bootstrap discovery/deferral/script-mode-install-guard legs; +`t-rust-cxxbridge` / +`t-rust-cbindgen` -- argv tables + STUB-tool rule legs (fixtures/cxxbridge, fixtures/cbindgen, fixtures/tool-stubs; discovery+lock gate, generated tree layout, real C++ compile of generated sources, functional -E env asserts through the stub's echoed header, touch-rerun DEPENDS edge, signature guards); the two live legs +`t-rust-cxxbridge-e2e`/`t-rust-cbindgen-e2e` CONTRACT-SKIP cleanly (exact lines recorded in the WP7 report) pending `# requires: cxxbridge-cmd`/`cbindgen` + crates.io + the cargo-install authorization; WP8: +`t-rust-installplan` -- pure planner row tables (kinds x destination overrides x prefix folding x permission override x component/configurations stamping x header rows x implib basename) + 3 guard pins; +`t-rust-install-export` -- full-shape install (custom RUNTIME dest, one COMPONENT, PUBLIC_HEADER) with layout/exec-bit asserts, per-component `--install --component` filtering both ways, a find_package(CONFIG) consumer that COMPILES against the staged header, RUNS through the staged .a, and the stripped-stub `pow` negative leg -- existing `t-rust-install-e2e` passes UNEDITED through the planner path; earlier WP6: +`t-rust-knobs` -- global VERBOSE/ALL/NO_DEFAULT/CARGO_FLAGS tokens in generated build.make, setter non-leak leg, Ninja `pool = console` USES_TERMINAL-polarity halves; +`t-rust-pkgver` -- canned-JSON pure tables + real-metadata legs on the import-ws fixture behind `# requires: system-rust`; +`t-rust-defaultkinds` -- kind-less STATIC;SHARED dispatch, BIN knob leg with `--bin` rule text, opt-out FATAL, mediator-clash loud failure; earlier WP5/WP5b: +`t-rust-crossplan` -- TARGET naming/copy tables, cc-rs trio gate, generated --target/hostbuild/order/no-op legs; +`t-rust-linkplan` -- linker-plan tables + explicit/wrapper/default/CXX/sysroot-gate/run-prefix children; +`t-rust-musl` real cross e2e; `t-rust-executables` CARGO_TARGET leg flipped echo->consumed/gated per the WP5 contract); **2026-10-15 R3 round: offline 81/0/27, e2e 104/0/4 (t-rust-lib EXECUTES -- rlib at .cargo-target/debug/libdemo_core.rlib by real system cargo, bin unbuilt, aggregate edge live, reconfigure idempotent), matrix 6/6, gate.sh ALL GREEN (ctest offline + e2e)**; 2026-10-08 D33-round re-run: offline 58/0/30, e2e 80/0/8, matrix 6/6, ALL GREEN (node debug surface; t-node-vscode stub-driven offline pair executes the hook->DEFER->generator chain in both polarities, t-node-debug + nodeknobs-label + fusion-node-folder legs contract-SKIP recorded 730be52/7955c87/456d673); D32-round: offline 57/0/29, e2e 79/0/7, matrix 6/6 (python face: 5 new legs; t-python-dap contract-SKIP recorded in bc85202 -- no debugpy on host, leg never executed yet); 2026-09-30 node-round: offline 53/0/27, e2e 75/0/5** (D29 node bridge: +t-rust-node [4 legs, stub-driven], +t-rust-nodesetup-missing [inverse no-node probe], +t-rust-noderun/-badargs/-nodeknobs [A2 three-way lock: rust-knob non-leak / node-knob prefix / caller key]; node family joined the MC excl list per the install-export precedent; the stub layer exposed and fixed the missing PolyOrchNodeNpm tier-a dead branch]. 2026-09-30 lesson-review batch: PIT-35..41 + 3 minor captures -- fusion-loop DEFINED trap (Momus blocker 1), cmake -P quaternary, string(JSON) GET-vs-MEMBER, '@'-head target rejection (A1 amended), requires double-registration (veto fired on 3 cases), rename-sweep path collateral, family-idiom-copy-first) |
| CTest registration | `bash scripts/ctest.sh` / `POLYORCH_TEST_E2E=ON bash scripts/ctest.sh` | all ctest names namespaced `polyorch::<stem>` since `ff0217b` (host add_subdirectory isolation; bare-name double-register measured); standalone green: offline 44/44, E2E 65/65 (skip-contract) via the indirect `CMAKE_PROJECT_TOP_LEVEL_INCLUDES` pre-project injection that probes the host C++ driver and seeds `CMAKE_CXX_COMPILER_ID` before `project(... LANGUAGES NONE)` (measured 4.4.3); root files untouched (external rewrite in flight) (2026-09-22) |
| rust offline suite | `bash tests/run.sh` | rust cases 29/29 pass + 20 e2e-skip (2026-09-22, WP6: +knobs/+pkgver/+defaultkinds; WP8: +installplan; WP7: +toolplan/+cxxbridge/+cbindgen offline legs, +cxxbridge-e2e/+cbindgen-e2e gated; WP9: +9 command-layer e2e cases, all driver-gated offline) |
| rust e2e (system cargo) | `POLYORCH_TEST_E2E=1 bash tests/run.sh` | the seven legs rule-wiring / import-ws / link-c / install-e2e / install-export / profile-release / output-dir EXECUTE on the system toolchain behind `# requires: system-rust` (the driver composes the child PATH with `~/.cargo/bin`; profile-release composes it itself); since WP3 these children resolve through the rustup PROXY at `~/.cargo/bin` down to the concrete toolchain -- the proxy branch proven under real rustup 1.29.1. since WP5 the musl leg `t-rust-musl` executes the REAL cross route (rustup target x86_64-unknown-linux-musl: static bin + archive asserted by ELF magic + file(1), hostbuild fall-back to the distinct host dir; the static-PIE reality of rust 1.98 musl linking is documented at the case); `t-rust-link-c` additionally runs the WP5b `polyorch_rust_link_libraries` direction (Rust bin <- CMake C staticlib, marker `POLYORCH_LINKLIB_OK 7`). `t-rust-e2e` remains the single `# requires: pixi-rust` keeper for the FROM pixi route (env materialized every run, R-12 exposure confined to it -- it flaked once during WP3 and passed on re-run for 41/41) AND doubles as the live NON-PROXY proof: conda's rustc answers the `RUSTUP_FORCE_ARG0=rustup` tell as itself and that branch requires no rustup. `t-rust-install-export` needs no pixi: cargo-only std/extern-C fixture, find_package chain on the system toolchain. Full e2e suite wall ~6s warm; negative legs assert against the driver's raw `_configure.log`/`_build.log` (2026-09-22, WP3); WP7 re-run 2026-09-22: 54/56 with the two new tool legs contract-skipped, the `t-rust-e2e` pixi keeper PASSED this run (R-12 solved on re-attempt, not chased); WP9 run 2026-09-22: **63/65** -- the nine new command-layer legs EXECUTE on the system toolchain (8 behind `# requires: system-rust`, multitarget likewise; every explicit-PROFILE sibling passed a dedicated MC-Release run too), the same two WP7 tool legs contract-skipped, keeper green |
 cells export `POLYORCH_TEST_GENERATOR` beside `POLYORCH_TEST_CONFIG` so the fixture-driver cases build on the cell's generator+config (2026-09-22, WP3 re-run); WP6 re-run 2026-09-22: the three new cases rode every cell; WP8 re-run 2026-09-22: +installplan rides every cell, +install-export rides the classic cells and joins the MC-cell exclusion list (its fixture-driver artifact contract is single-config shape, like the four pre-WP4 harnesses; matrix.sh `excl` regex updated); WP9 re-run 2026-09-22: 5/5 with the excl list at six (the import-built multitarget fixture joins it -- per-config genex locations); the eight new explicit-profile/deterministic-path legs were additionally proven in a dedicated MC-Release ctest pass at authoring time); the R-12 conda-forge exposure in the `t-rust-e2e` keeper cell stood down this run (keeper green in all five cells; WP11 run 2026-09-24: offline 46/0/23, e2e 68/0/1 (+vscodedebug unit +vsdbg fixture), matrix 6/6 (MC cell forced the genex-location fix + explicit --config on the build leg), ctest 47 + 69) |
| **2026-10-08/09 flip rounds**: nodejs 26.10.0 + npm 11.19.1 installed via `pixi global` (was: absent); binaryen (wasm-opt 121) added 2026-10-09 to complete the WP18 prereq set (its absence hung `t-rust-wasm` on wasm-pack's implicit binaryen download -- PIT-55). POST-FLIP RE-RUN DONE 2026-10-09 (node-basic round): offline **65/0/26**, e2e **87/0/4**, matrix **6/6**, gates C1-C6 green -- supersede all pre-flip figures above; **D35 mount round 2026-10-09: GATE ALL GREEN full one-shot (offline 67/0/26, e2e 89/0/4, matrix 6/6, ctest x2, C1-C6)**; **D37 node-TS round 2026-10-09: GATE ALL GREEN (offline 68/0/26 after t-node-ts-debug joins the EXECUTE set) -- C4 was red on Chinese plan-excerpt briefs in the gitignored `.superpowers/` SDD scratch, ruled same class as `.omo` and added to conventions.md C4 SKIP (gate.sh regenerated via gate-gen.py)**; **D36 button-repair round 2026-10-09: GATE ALL GREEN one-shot (same counts, offline re-confirmed 67/0/26 after leg 4) -- 6 remote-button paths repaired (PIT-57), t-examples-gates gained leg 3 (SOURCE_DIR path scan) + leg 4 (README `--target` names vs registered targets; both negative-proofed), button FOLDER mirrors `examples/<dir>`, `_requires` PM probe tier-synced (PIT-58), rust-wasm rules pin `--mode no-install --dev` at last (PIT-55 recurrence closed; wasm+node legs now EXECUTE hang-free)** |
| skip counts are environment-conditional | compare node presence (`command -v node corepack npm` + the pixi-env glob) before comparing suite numbers | node-family cases gate on `# requires: node` (PATH -> `~/.pixi/bin` -> pixi-env glob -- the system-rust driver-PATH doctrine, D29); the 53/0/27 figures are THIS host's (no node/pm in the tool shell); a host with node legitimately reads fewer skips (2026-10-08, doc-audit finding 10) |
| skip contract + self-lock (veto path re-proven live: PIT-39 round fired it on 3 unmarked cases) | scratch-copy proofs (repo untouched): canary tripwire fires; executed==0 tripwire fires; unmarked ": SKIP (" vetoes in BOTH drivers; poisoned-HOME run -> 3 contract skips (run.sh skip count) / 3 ctest Skipped, rc=0 | pass (2026-09-22, D15) |
| rust-basic standalone chain | `cmake -S examples/rust-basic -B <b>`, then `--build --target greet-build` + `--target greet-run` | configure (system route, no network) -> cargo build -> greet-run prints `hello, world!` (2026-09-22, WP2; re-run 2026-10-15 with the live button names after the greet-cargo/run-greet rename drift was caught; cargo from `~/.cargo/bin` on the composed PATH; embedded-host env caveat PIT-14 unchanged -- the wrappers strip compiler-shaping env) |

## Open Items

- [ ] **T-H7 legacy-knob removal gate** (the T-H7.1 removal contract): delete the three compat reads (PolyOrch_{RUST,NODE,PYTHON}_VSCODE_DEBUG -> the PolyOrch_VSCODE_DEBUG_* family) when BOTH hold: (a) zero grep hits for the three old names over both repos' formal surfaces, (b) one minor cycle since landing. One cleanup commit: compat reads + STATUS lines + this line, together.


- [x] **O1 RESOLVED** (2026-09-20, D10) -- validation repository is the sibling monorepo hosting this checkout; identity recorded only in the git-excluded plan zone per C6
- [x] **O6 RESOLVED** (2026-09-22) -- Linux contact happened in force: every e2e/matrix leg (incl. the real musl cross route) ran on this Linux/x86_64 host; the CMake surface itself is host-agnostic, so no platform-specific amendment was needed
- [x] **O9 RULED** (2026-09-22, D17) -- invariant 2 governs configuration, not artifact bytes; staged copy into standard dirs permitted, uniform path = layout convention, native paths may ride debug metadata; contracts amended same commit; unlocks full-port WP4
- [ ] **D10.4 experiment residual** -- the earlier claim "engine and environment manager are not installed" is stale (verified 2026-10-08: xmake at ~/.local/bin, pixi 0.78.0 on PATH); what remains open is the prototype-tree absence and re-implementing the cargo bridge from the contract on the validation target (plan zone S1-S2, C6-scoped)
- [x] **L2 RESOLVED** (2026-09-29, D26/WP16): PyO3 delivered as rust-pyext (abi3 cdylib + polyorch_rust_pyext + LANGUAGE_PRODUCT python); maturin/wheel packaging remains out (direct .so consumption is the delivered shape); napi-rs and wasm-pack delivered alongside (rust-nodejs, rust-wasm)
- [x] **D33 rounds 2-3 + D34 + D35 + D36 + D37 LANDED** (committed 2026-10-10 as `48b4a21..471a82f`: carrier, python mounts, TS debug surface, examples repair, memory; working tree clean; offline 68/0/26 at HEAD)
- [x] **D37 LANDED (subagent-driven, 2026-10-09), committed with the D34/D36 stack (`48b4a21..471a82f`)** -- user-ruled "Plan A full + install tsc" (quotes translated from the user's Chinese) after rejecting the minimal-B shortcut. Node TS debug surface = built-entry + source maps: new example `node-ts-basic`; debug spec 7->8 fields (`${_dh}-build` stamped at registration), rows emit sourceMaps (every node row) + preLaunchTask (8th-field-gated) + a tasks.json mediator row merged rust-then-node into the byte-frozen marker; `_polyorch_node_vscode_rows` widened to 3-arg (LAUNCH_OUT TASKS_OUT); tsc three-tier prereq probe + STATUS-degrade; new `t-node-ts-debug.cmake` (live tsc + dist/map/demo + byte pins + negative proof). tsc 6.0.2 via `pixi global install typescript`. Gate.sh one-shot ALL GREEN: offline 68/0/26, e2e, matrix 6/6 (incl MC), ctest x2, C1-C6. Native strip (route B) stayed documented-fallback. POST-REVIEW FIX (PIT-62, user-found VSCode F5 `tsc: not found`): `_polyorch_node_rule_path` wraps all 4 PM mediators in `cmake -E env PATH=<node>:<pm>:$ENV{PATH}` (node twin of rust PIT-14) + example PolyOrchNode_BUILD_ENV_PATH=<tsc>; e2e builds under PATH=/usr/bin:/bin (RED->GREEN lock). offline 68/0/26, e2e 90/0/4, matrix 6/6. PIT-63: node debug default OUTFILES corrected (.map -> generated .js + node_modules excl), restoring TS breakpoint prediction (user-found grey F5; F5 CONFIRMED by user 2026-10-10 after reconfigure); pinned in t-node-ts-debug. offline 68/0/26, matrix 6/6.
- [ ] **python face beta awaits corpus** (D32 scope line): test/wheel/import verbs, uv/maturin integration, mixed python<->native debug (needs py-spy/compound-launch research) -- none built, none claimed

**Experiment-field: first contact DONE** (2026-10-08, D29 note) -- the host's web-glue cargo step builds through the rust face (wasm family landed from it, 539c74d); still open: the workspace-IMPORT surface awaits a real frontend package, and O4 -- do not treat those as adjudicated
- [x] **O3 RESOLVED** (2026-09-20) -- project-level addon declaration confirmed: `add_addons("<name> <range>")`, resolved versions pinned in `xmake-addons.lock`, registry at `~/.xmake/addons/addons.conf`; see `decisions.md` D6
- [ ] **O2 -- a decision, not a verification.** The whitepaper's `xmake-idea`/DAP claim found **no support**: zero matches for `xmake-idea`, DAP or `launch.json` across the vendored corpus, whose only VS Code debug path debugs Xmake's own Lua. Remove or annotate the claim in `docs/whitepaper.md`
- [ ] **O4 -- narrowed.** vcpkg/conan **as Xrepo package sources is confirmed** (`xrepo install vcpkg::zlib`, `conan::zlib/1.2.11`); the open half is bringing them **inside a Pixi-managed environment** -- Pixi is mentioned nowhere in the corpus. This is the last violation of the D4 pinning invariant
- [ ] **O5 -- reframed.** `xmake.executable` / `${workspaceFolder}` is documented nowhere; the documented knob for pinning a project-local binary is `XMAKE_PROGRAM_FILE` (plus `XMAKE_PROGRAM_DIR`). Verify against `xmake-vscode` itself, then pick D7's mechanism
- [x] **addon-version detection CLOSED as dormant** (2026-10-10 doc-audit) -- D16 retired the addon form: nothing installs, nothing can shadow; the question belonged to the retired D6 mechanism. D6 carries the revision note; `docs/modules/03-error-model.md` row marked dormant in the same round
- [ ] **Review the whitepaper's unsupported claims** -- Guild (PIT-2) and the CLion/DAP assertion (reinforced by the O2 finding above)
- [ ] **Fill the openspec coverage gap** — PolyOrch ships `apply-change` / `archive-change` / `sync-specs` but no `explore` / `propose` / `verify`. Generate them from the `openspec` CLI, their canonical author, rather than porting a drifted sibling copy; see D9
- [x] **`doc-audit` PORTED** (2026-09-20) — re-authored in English from a sibling repository's copy and rebound to this repository's documents and `C` / `D` / `PIT` numbering; see D9
- [x] Source surface landed: single pixi CMake module + scripts + tests + examples (D12)
- [x] D3 vs reality gap RESOLVED (2026-09-23, user ruling option a: the addon form is retired; decisions.md D3 amended in place): the in-tree surface is CMake; D3 records the implementation as Lua-in-an-Xmake-addon -- amend the decision or fold the CMake modules into the addon plan (doc-audit question)
- [x] Rust helpers landed: dual-route toolchain + build/test/run/clean wrappers (D13); example `rust-basic` lands with the squad's commits; cross-`--target` routing deliberately out of v0 scope
- [x] **Corrosion gap backlog CLOSED via D14 execution** (`602273f..7ac0c71`): profile<->CMAKE_BUILD_TYPE, ALL/NO_DEFAULT features + RUSTFLAGS/env/cargo-flags setters, --unset host-leak isolation, native-static-libs link interface (+ C-consumer proof), metadata batch import, install+export stubs, PREBUILD seam, three-tier testing (identity pins, rule-wiring, matrix).
- [ ] **Rust deferred register** (post-D14, explicit non-gaps): cross-`--target` routing + hostbuild + cc-rs forwarding **LANDED in WP5**, linker control plane (explicit knob / wrapper / RUNNER / link_libraries) **LANDED in WP5b** -- real-musl legs green; the emulator/THINLTO/OBJC/RC/ASM cluster + Windows/Android derive chains DEFERRED with grep-evidence at the port ledger (mechanism absent from the pinned c4786e7); multi-config output staging / `IMPORTED_LOCATION_<CFG>` cluster **LANDED in WP4** (D17-governed; deviations ledgered); workspace/version/knob cluster (import-time global ALL_FEATURES/NO_DEFAULT_FEATURES/CARGO_FLAGS/VERBOSE/NO_USES_TERMINAL defaults, `PolyOrch_RUST_DEFAULT_KINDS` pair dispatch, `polyorch_rust_package_version` + `POLYORCH_RUST_PKG_<name>_VERSION`) **LANDED in WP6** (stale brief anchors registered in the ledger); install/export **non-root half LANDED in WP8** (full keyword surface through `_polyorch_rust_install_plan`, generated `<export>Config.cmake`, fixture-level find_package chain; stale brief anchors -- COMPONENTS/ARCHIVE_OUTPUT_ARTIFACTS/per-component blocks -- registered as extensions/absent in the ledger) -- still deferred there: MC/per-CONFIG replay-stub staging, file-set/`install(DIRECTORY)` header walks, and the root `PolyOrchConfig.cmake` + PolyOrch-package export chain (BLOCKED-ON-HOST); **WP7 live tool legs EXECUTED** (2026-09-22, user-authorized: `cargo install --locked cxxbridge-cmd`/`cbindgen` -> cxxbridge 1.0.202 / cbindgen 0.29.4 at `~/.cargo/bin`, rollback `cargo uninstall`; e2e suite 65/0/0 skip-free; ALLOW_INSTALL proven end-to-end into an ISOLATED `--root` (configure reports the deferred decision, the build-tree rule runs the real install, the installed binary answers its version gate); `cargo tree -i cxx` derivation pulled 1.0.202 from a live lockfile; one product fix from the live contact -- macOS install_name rewrites at install; local (crate-scoped, `cargo rustc`) rustflags; INHERITABLE feature propagation; rustc floor gate LANDED in WP3 (`PolyOrch_RUST_MIN_VERSION`) -- still deferred: a cargo-side floor, ceiling/RANGE-exclude forms, and the reference's cross-toolchain version auto-scan (ruled deviation in the port ledger); `Rust_LLVM_VERSION` parsing: exists at the pin (find:645-649 parses 'LLVM version:' from rustc -vV) -- registered as DELIBERATELY NOT PORTED: no PolyOrch behavior gates on rustc's LLVM; revisit if one ever does; per-crate native-libs variance; ctest-vs-run.sh SKIP asymmetry CLOSED by WP0 (contract skip shape + dual-driver vetoes + SKIP_REGULAR_EXPRESSION; the matrix MC exclusion list is the only deliberate asymmetry, documented in matrix.sh).
- [x] **Gate runner landed** -- `scripts/gate.sh` (canonical C1-C6 embedded as base64 from conventions.md + the suite one-shot) + `scripts/gate-gen.py` (refresh-only path, PIT-19 encoded) + `scripts/ctest.sh` (D20 indirect entry). Proven live across the 2026-09-30 rounds; C2's teeth fix of 2026-10-08 required a regen (gate-gen.py), which the header already mandated
- [x] **D16 prose sweep DONE** (2026-10-08 doc-audit, finding 3): architecture.md got a head D16-lens + 13 inline amendments (invariants 3/4/6, both layer diagrams, pinning table, symmetry + holes paragraphs, the Superseded bullets, the whitepaper authority phrase); derived/adapters.md + derived/cli.md got D16-lens banners + inline reads; D6 retired-by-D16 noted at the reproducibility paragraph. Mechanism: derived docs keep v1.0 statements under a supersession lens (C2: they derive the whitepaper, they do not rewrite it). Residual by design: prototype-model diagrams/IDE tables remain as *target* drawings -- governed by the lens, not deleted

## History

MediaServo-era memory (through 2026-08) was **removed** from PolyOrch on 2026-09-18 — no in-repo copy is kept. Source of truth remains the `DEVSYS/MediaServo` repository.

### Open item RESOLVED (2026-10-12): EXAMPLE kind shipped (D40)
The gap below closed the same day: D40 added the EXAMPLE artifact kind (cargo --example argv,
<profile>/examples/ dir segment, copy-plan + RUNTIME staging + install-plan + metadata rows),
pinned by t-rust-exampleplan; version 0.1.1 -> 0.2.0. The host consumed it the same round (its
examples plane migrated to rs-<E#> handles; its cmake-smoke drives a stale-sentinel floor
negative leg against the 0.2.0 marker). Upstream push pending (gitee auth expired on this
host): 457234e unpublished -- hosts' fresh clones cannot resolve their gitlink until it lands.
## 2026-10-15 -- D43 SR1: pnpm workspaces in the node face (v0.4.0)

packageManager probe selects npm|pnpm (per-PM dispatch tiers; the PM_NAME
workspace-flag template became reachable for the first time -- the loop was
shipped, the probe was the missing half); import accepts pnpm-workspace.yaml
`packages:` under a pnpm PM, hard error kept otherwise. Offline case
t-node-pnpmws (probe + enumeration + polarity legs, stub knobs deterministic);
suite 78 pass / 2 env-classified fails / 29 skip; sentinel version pin 0.4.0.
Host driving the request: MediaServo (polyorch-adoption S5), consumed via the
same-round gitlink bump; push to gitee pending host-side credentials.

## 2026-10-22 -- D44 SR2: PACKAGE-scoped clean (v0.5.0)

polyorch_rust_clean gained PACKAGE/MANIFEST (per-crate `cargo clean -p` via the
sanctioned wrapper, manifest-parent WORKING_DIRECTORY, corr per-target button
shape); the whole-face rm -rf stays byte-stable when the keyword is absent.
New cases: t-rust-clean (offline, build.make-level pins; first draft's
POLYORCH_CHILD2 spawn-before-guard recursion hung the driver -- guards now
precede spawns, commented) + t-rust-clean-e2e (real cargo, sibling survival +
rebuild, ran GREEN on the host box). Suite live: 79 pass / 2 env-classified
fails (fusion/bindings, unchanged from S0 baseline) / 30 skip (e2e leg run
separately). Companion: t-embed-sentinel version pin 0.4.0 -> 0.5.0.
Host driving the request: MediaServo (polyorch-sr2-clean-scope); push to gitee
pending host-side credentials.

## 2026-10-22 -- D45 SR3: CTEST keywords on rust+node test verbs (v0.6.0)

polyorch_rust_test/polyorch_node_test gained `CTEST` + four prefixed keyword args; the
entry shares the button's command vector by construction (single assembly). node_test
finally gets its UNPARSED FATAL. Pins: t-rust-ctest (offline: single-source argv
equality across CTestTestfile/build.make, defaults, explicit legs, negative leg,
child-guard-before-spawn shape inherited from SR2) + t-node-ctest (workspace fixture,
PM stubbed, loud-skip posture leg) + t-rust-ctest-e2e (real cargo: `ctest -R` passes the
crate suite through the registered entry -- ran GREEN). Sentinel companion 0.5.0->0.6.0.
Host: MediaServo SR3b retires both sanctioned-internal reads.

## 2026-10-22 -- D46 SR5: install-face primitives P1..P7 (v0.7.0)

polyorch_rust_install reached install(TARGETS) parity for the foreign cargo
files. Row encoding grew an optional 7th tag field (RENAME/LINKCODE/CODE/DIR);
tag-free rows keep the exact legacy 6-field shape, so the t-rust-installplan
table locks stayed byte-untouched (the byte-stability negative). P1 version
chain per cmake semantics (missing side = the other's value) with
file(CREATE_LINK SYMBOLIC) legs -- the plan's install(FILES SYMLINK) sketch
is invalid (the keyword does not exist, measured 3.31.8+4.4.4); P2 NAMESPACE +
handle=alias + COMPONENTS partitioned replay stubs with a dispatching Config;
P3 EXPORT now MANDATES SUITE_VERSION+COMPATIBILITY (ConfigVersion via the
standard module) -- four in-repo callers updated same stroke; P4 tree copy
(contents form), P5 non-recursive glob into the PUBLIC_HEADER row shape,
P6 opt-in STALE_GLOB sweeps before the copy legs (keep-manifest = this call's
landed names), P7 STRIP legs gated on CMAKE_INSTALL_DO_STRIP (--strip provably
skips install(FILES) rows; windows documented unstripped). Measured traps now
pinned: keyword truthiness swallows SOVERSION 0; empty elements collapse
parallel cmake lists (aliases + component texts ride indexed vars); relative
--prefix makes file(GLOB RELATIVE) silently empty (every install-time leg
absolutizes its base); Config-mode must raise unknown-component errors itself.
New cases: t-rust-installplan-versions, t-rust-installplan-export,
t-rust-installplan-stage, t-rust-install-versioned-e2e (fixture
install-versioned; ran GREEN: chain + size witness both directions + consumer
run + unknown-component bite + stale sweep). Existing t-rust-install-e2e and
t-rust-install-export reran green against the rewritten executor. Suite live:
84 pass / 2 env-classified fails (fusion/bindings, unchanged baseline) / 32
skip. Sentinel companion 0.6.0->0.7.0. Host: MediaServo SR5/SR4 -- SR4 opens
on this surface. Push to gitee pending host-side credentials.

## 2026-10-22 -- D46 follow-up: policy-neutral keep-test (v0.7.1)

Consumer (MediaServo SR4 L3) caught P6's generated install script using `IN_LIST`:
policy CMP0057 of the SCRIPT context is NEW, the project's cmake_minimum_required is
not consulted for install-time scripts -- the sweep leg died with "Unknown arguments"
at real install time in a low-policy parent tree. Fix: list(FIND)+LESS, same shape,
policy-free. The combined e2e passed before because its child project set the policy;
measurement lesson: an install-script leg must run under the CONSUMER's policy floor,
not the fixture's convenience. Version 0.7.0 -> 0.7.1 (fix) + sentinel companion;
stage case pins the new text.

## 2026-10-26 -- D47: PolyOrch_NODE_STRIP_SCOPES knob (v0.7.2)

Node sanitize path grew the opt-in scope strip: PolyOrch_NODE_STRIP_SCOPES is a
LIST of scopes ("@org"/"org"/"org/" forms equivalent) removed from a member's
sanitized handle before the prefix is applied -- '@mediaservo/admin' + prefix
'mediaservo-web' -> 'mediaservo-web-admin-build' (the consumer's double-name
elimination). Single implementation point (_polyorch_node_sanitize_name) so
members, workspace-dep edges, and debug labels stay identical by construction;
duplicate-handle FATAL preserved and pinned post-strip. OFF = byte-identical
legacy behavior. New: fixture node-strip-scopes + t-node-strip-scopes (ON / OFF
byte-identical / three scope spellings / collision FATAL). Version 0.7.1 -> 0.7.2
(sentinel companion CMakeLists.txt only -- this face is property-carried).

## 2026-10-26 -- D48: polyorch_bootstrap_hint failure-path bootstrap (v0.7.3)

New PolyOrchBootstrapHelpers.cmake (D48 in decisions.md): synchronous settings.json
writer + two-step guidance on the configure-failure path (CMake Tools first-open
chicken-and-egg, consumer ide-bootstrap round). Sync twin of the debug region
writer (DEFER never fires on FATAL -- measured); ${workspaceFolder} literal rows;
polyorch-new park contract; absent branch exits 0 with the environment-bootstrap
pointer. Three offline cases (t-bootstrap-hint / t-bootstrap-system-shape /
t-bootstrap-park), guard-before-spawn discipline (first draft's private-switch
FATAL guard recursed the driver into re-exec infinity -- the guard must check
ck_child_fail's own POLYORCH_CHILD). Version 0.7.2 -> 0.7.3, sentinel companion
pinned. Suite on this box: 77 pass / 8 fail / 37 skip -- the 8 = the S0-era
host env class, stash-reproved byte-identical at HEAD (no ~/.cargo/bin on the
tool PATH: example-run, bindings, cpplib, fusion, knobs, nodejs, pyext, wasm).
Measured traps pinned in comments: set() two-arg builds a LIST (the ";"
separator lands in the written file -- use string(APPEND)); ck() token-joins
and mangles escapes (string(COMPARE EQUAL) for escape-sensitive pins); STATUS
rides stdout under capture (judge the combined stream).

## 2026-10-26 -- D48: polyorch_bootstrap_hint configure-failure guidance (v0.7.3)
- Need: CMake Tools opens a workspace with the system cmake while the toolchain lives in a pixi env; the first configure FATALs in polyorch_rust_setup and no success-path generator can ever fire. New module PolyOrchBootstrapHelpers.cmake: polyorch_bootstrap_hint(CANDIDATE_CMAKE) writes .vscode/settings.json synchronously (DEFER dies on FATAL) with a managed region carrying "cmake.cmakePath": "${workspaceFolder}/<rel>" (literal; absolute fallback when the candidate is outside CMAKE_SOURCE_DIR) + cmake.configureOnOpen, and prints the two-step guidance (Delete Cache and Reconfigure / reload window). Candidate absent -> init guidance, no write. Region contract = the debug face's marker-pair shape in a self-contained twin writer (M1/M3); PolyOrch_VSCODE_DIR honors caller plain variables (probe-caught: plain set() before include was shadowed by the CACHE-only read -- fixed via DEFINED-first).
- Tests: t-bootstrap-hint (T1 project-mode child configure -> settings created with workspaceFolder literal + markers + configureOnOpen + two-step guidance; T1b out-of-workspace candidate -> absolute fallback row; V2 region REPLACED + relocation updates row + user region above BEGIN untouched byte-exact), t-bootstrap-badargs (guard-first, POLYORCH_CHILD re-exec recursion guard), t-bootstrap-park, t-bootstrap-system-shape; t-embed-sentinel version assertion bumped 0.7.2 -> 0.7.3 with the bump. Suite: 77 pass / 8 fail (the pre-existing env-class set, stash-proven identical at HEAD) / 37 skip.
- Version 0.7.2 -> 0.7.3 (patch bump, consumer floors stay put per the D47 precedent). include wiring in CMakeLists; .scratch gitignored.

## 2026-10-26 -- D49: execution-truth PATH/LIBCLANG pinning (v0.7.3 same-stroke)
- Need: the IDE build buttons died on `could not execute process rustc -vV` even after D48 fixed the configure -- root cause: _polyorch_rust_command gated the PATH wrapper on POLYORCH_RUST_ROUTE=="pixi", but a cargo found via the cmake binary's own-dir search lands with ROUTE=system -> bare-cargo else-branch -> cargo's rustc child (PATH-resolved) starved. Discovery-route (accounting) had been conflated with execution needs.
- Fix (execution-truth predicate): the wrapper now keys on POLYORCH_RUST_BIN_DIR being non-empty (the honest condition -- whenever the bin dir is known, its siblings ride PATH), plus the same-shape LIBCLANG_PATH pin when <bindir>/../lib/libclang.so exists (bindgen's probe; unset otherwise so system libclang keeps working). The Corrosion property: discovery results are pinned into the build rules, not re-derived from ambient PATH.
- Companion (D48 face): bootstrap settings.json gains cmake.environment {PATH prepend, LIBCLANG_PATH} for the IDE surface (probe-caught hazards fixed: literal ${env:PATH} needed the $-split trick; cmake regexes are POSIX-basic so \.\. matches any two chars -- [.] is the literal form; ck_str became a function because macro argument substitution re-expanded the generated content).
- Proof: pure-desktop-PATH build of mediaservo-client-build (the exact user incident) now compiles to Finished (2m23s) with zero env setup; all-gates PASS; suite 77/8/37 (env-class unchanged).

## 2026-11-03 -- D50: third-party dependency face P1 (v0.8.0)

- Need: supplier-side first drop of the sr8 third-party plan; all r4 review corrections baked in before the first line shipped (C1 compiler-hijack discipline, C2 dual-track deferred to the consumer batch, H2 explicit verbs, H3 half-group refusal, M1 recipe-in-key, M2/O-3 effective-config keys, M3/L7/L8 manifest posture).
- Tests: 11 new t-thirdparty-* cases, all green through tests/run.sh; suite 88 pass / 8 fail / 37 skip (the 8 = the pre-existing env-class set, byte-identical at HEAD). New capability probe `cxx` (PATH -> ~/.pixi/bin -> ~/.pixi/envs/default/bin, the system-rust alignment argument). Fixture thirdparty-basic packs its archive at RUN time (cmake -E tar czf + file(SHA256)) -- no binary fixture in the repo, no committed hash drift.
- Measured traps pinned in comments (four of them bit during bring-up): (1) cmake regexes have NO {n} quantifier -- [0-9a-f]{64} matches nothing, hash gates silently refused every real hash until LENGTH+class replaced it (_polyorch_tp_is_hex64); (2) string(JSON)'s ERROR_VARIABLE only catches PARSE errors, a missing member is a hard kill -- presence is probed on the raw text ("key"[ ]*:) before any read; (3) file(GLOB LIST_DIRECTORIES) trailing-slash behavior differs across cmake versions -- the flatten step must IS_DIRECTORY-test, a list(FILTER "/[^/]+$") excluded EVERYTHING; (4) ck() cannot take STREQUAL "" (the empty quoted arg evaporates in macro ARGN -- _inc's own documented rule) and cmake FATAL text folds across lines, so multi-word regexes over flattened child output accept [ ]+ runs.
- Two design defects caught by the tests themselves, both fixed in the helper: the fetch stamp returned a dead path when the source tree had been deleted (stamp = inputs memo, never proof the outputs survived; re-extract on vanish), and the re-acquire sweep once deleted the whole payload root, taking the recipe face's install-<cfg> dirs with it (the sweep now touches only fetch's own outputs).
- Version 0.7.3 -> 0.8.0 + t-embed-sentinel companion 0.7.3 -> 0.8.0. MediaServo floor 0.7.0 -> 0.8.0 same stroke (H5: floor and version move together; docs/modules/06-thirdparty-face.md is the new face page; inventory 48 -> 54).

## 2026-11-03 -- D50 P2: package cache pack/unpack (v0.8.0 line, additive)

- New verb polyorch_thirdparty_package + recipe PACKAGES_DIR/PACKAGE_FORMAT/
  TRIPLET/PACKAGE_OUT. Verdict order: install-sidecar identity -> package
  cache -> build. A hit unpacks into the install prefix and logs "zero
  build"; a hit never recreates build-<cfg>/.
- Sidecars: <pkg>.sha256 (bare hex) + <pkg>.manifest.json; both mandatory
  before any unpack. Missing pair / sha mismatch / key mismatch / extracted
  tree without manifest -> FATAL.
- Relocate gate: absolute path tokens in *.cmake/*.pc/*.pri (system prefixes
  allowed) -> FATAL "not relocatable"; the relativized twin packs. Both
  directions pinned by t-thirdparty-package-relocate (no cxx needed).
- Measured trap (new): CMake 4.4 dropped `--format` from `cmake -E tar`;
  cf out.zip/out.7z silently write POSIX tar (file(1)-verified). FORMAT
  tar.gz is the only writable value; zip/7zip FATAL as a declared seam.
- Suite after P2: 91 pass / 8 fail / 37 skip (8 = the pinned env-class set).
  Inventory 54 -> 55; docs/modules/06-thirdparty-face.md gained the package
  cache section; provider seam text for prebuilt/system re-pointed at P3+.

## 2026-11-03 -- D50 P3 supplier support (same 0.8.0 line)

- fetch PATCH_COMMAND (command-shaped patches: CWD = source tree, command
  text in the stamp dossier; measured: the SDL guard script applies 4 sites
  idempotently), recipe patch_command (relative elements resolve against
  the recipe base) + fetch_only (F8 wrappers: no build/install/cache),
  build/recipe MAKE_PROGRAM (-DCMAKE_MAKE_PROGRAM for sanitized-PATH
  children). Trap pinned: a ninja that only lives in an activated env
  vanishes under the sanitized PATH and project() dies with a misleading
  "CMAKE_C_COMPILER not set" -- pin the tool's absolute path.
- 2 new cases (fetch-patchcmd, recipe-fetchonly); suite 93/8/37.
- Consumer side (MediaServo 6eac70e->P3): build gui-deps verb + recipes +
  ImGui wrapper moved to cmake/gui-deps (single definition point).

## 2026-11-03 -- D50 P4: dependency providers (same 0.8.0 line)

- build/recipe DEPENDENCY_PROVIDER none|system|pixi (default none),
  PIXI_ENVIRONMENT, SANITIZE_ENV; the pixi child env = `cmake -E env` with
  the six compiler-direct-read vars --unset and the prefix's include/lib/
  pkgconfig SUB-paths injected (bare prefix refused by construction, C1);
  explicit compiler required; lock sha + env name + provider ride the key
  (fingerprint gained PIXI_ENVIRONMENT).
- readelf -d runtime audit after pixi builds: prefix RUNPATH -> manifest
  pixi_runtime_required + WARNING; missing readelf = loud "not audited".
  PATH-only readelf discovery on purpose (tests fake it; traps pinned: a
  pre-set empty result variable makes find_program skip the search, and the
  CACHE entry must be dropped per call).
- 2 cases (provider-pixi envprobe assertions, provider-seams refusals +
  audit legs); suite 95/8/37. ck() cannot carry multi-word MATCHES patterns
  (token-join trap) -- the case asserts via local _ckm/_cknm functions.
- Consumer (MediaServo 80ce338->P4): pixi.toml gui-deps env + lock re-resolved
  same stroke (L5), `build gui-deps --provider pixi --pixi-env gui-deps`
  with /usr/bin/cc,c++ explicit, provider path tag (linux-desktop-pixi),
  import side MEDIASERVO_GUI_DEPS_PROVIDER. Real-box proof: SDL installed
  against conda xorg packages, audit clean (2 ELFs), import leg resolved the
  aliased target; default none keeps the P3 layout untouched.

## 2026-11-04 -- sr8 r6: the P7 prereq adjudications land (O4 closed here)
- Parent plan polyorch-sr8-thirdparty-face gained §3.1 (five one-by-one rulings): O4=A dual-track tool supply (conan via conda env, vcpkg-tool via our own thirdparty face -- the conda vcpkg package measured dead at 2023.04.15); O-10=A per-library pin islands (manifest+baseline / conanfile+lock, pin hash into key); O-11=A cache layering (P2 sidecar identity is the ONLY verdict; vcpkg/conan caches pinned anchor-local, ephemeral, not keyed; CACHE_DIR absorbed by the WORK_DIR anchor); O-12=C supplier-derived triplet + conan profile GENERATED from cmake facts (hash into key, call-site override); O-13=C conditional entry (P7 ships NO overlay channel -- loader FATALs on vcpkg/conan + patch fields; trigger = a real candidate).
- Evidence survey (in-plan): QExt/CxxKit InstallVcpkg.cmake -- pipeline shape borrowable (install/export --raw -> archive -> unpack-consume, build-time needs no vcpkg: isomorphic with our H2 + import face); six defects are exactly our already-built medicines (key-less naming, existence verdicts, clone-into-source-dir, configure-time install, no pin, no sha/provenance); borrow list: raw-export flat prefix, triplet+link-mode suffix table, TOOLS double tree, NO_FALLBACK strict-first (P7 default: pre-baked archives + FATAL pointing at generation commands; auto-fallback deferred).
- architecture.md O4 row closed (RESOLVED 2026-11-04, dual-track form). Docs only; zero code touched this stroke.
