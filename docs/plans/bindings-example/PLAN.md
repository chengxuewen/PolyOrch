# Rust-Core Multi-Language Bindings Example and Web UI Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use `executing-plans` (inline) or
> `parallel-subagent-delivery` to implement this plan task-by-task after explicit
> user authorization. Steps use checkbox (`- [x]`) syntax for tracking.
>
> **Status: base scope and H1 follow-up implemented and verified locally
> 2026-12-29; H1 was revised after `expert-panel-review` 2026-12-29 and then
> authorized/implemented. Post-H1 dist-structure adjudications 1-12 are all
> ruled (2026-12-29) and implemented locally in slices F1-F5 (see Follow-Up
> Implementation Tasks; evidence appended to the bindings evidence record). The
> test/acceptance/gate coverage matrix is recorded in "Follow-Up Rulings Review"
> below; optional monolithic release archive was not generated.**
> Re-review rulings R1-R10 applied; R11 distribution target was superseded by
> R12 task-based selective build/install composition, and R12 was superseded by
> R13/H1 (implemented locally 2026-12-29); evidence in
> [`../../governance/bindings-example-evidence.md`](../../governance/bindings-example-evidence.md)).
> The base bindings workspace was adopted 2026-12-28; the frontend web UI target
> using the Rust crate's TS/JS binding was added to the scope by the user on
> 2026-12-28. The 2026-12-28 re-review found the clean/needs conflict, missing
> real run entrypoints, and test/environment gaps resolved below by rulings
> R1-R10. The only core change is the narrow R1 clean-planning fix; no config
> schema change is required. No push, public tag/release, or remote CI claim is
> made by this plan.

**Goal:** Add a public PolyOrch example workspace where a Rust core crate
depends on a C++ utility library, exports a stable C ABI, and is consumed by
usable bindings and runnable usage examples in C, C++, Python, C#, and
JavaScript/TypeScript for Node. Add a browser frontend web UI project that uses
the Rust crate through the TS/JS Node binding via a local Node HTTP bridge.

**Architecture:** One `examples/bindings/` workspace (name
`bindings-example`) uses existing `cmake`, `cargo`, `python`, `dotnet`, and
`node` adapters with explicit typed `needs` edges. The C++ utility library
`cpp_util` packs a standard CMake SDK and includes a small `cpp_util_demo`
executable for real CMake `run`/CTest coverage; the Rust crate `rust_core` links
that SDK in `build.rs`, exports `libpolyglot_core.so` plus a C ABI header, and
includes a small CLI binary so Cargo `run` is real. Each language binding is its
own PolyOrch target with `needs = ["target:rust_core#build"]` and a native usage
example. A `web_ui` Node target serves a zero-dependency browser TS/JS frontend
and calls the existing Node binding from a local HTTP server; browser code never
loads a Node-API addon directly. R1's narrow core planner fix keeps `clean` free
of target-level build prerequisites.

**Spec:** This `PLAN.md` is the single plan and analysis record for the
bindings example and web UI. Base R12 scope is implemented locally; H1
(per-target install actions + four combination tasks) is planned, revised after
expert-panel review 2026-12-29, and pending explicit authorization. No core
product behavior, config schema, diagnostic code, lock format, CLI query schema,
or TUI code change is required. Web UI browser bridge choices below are
recommended defaults and remain subject to confirmation at plan review.

## Re-Review Rulings (2026-12-28)

The re-review findings are adjudicated as follows; these rulings override the
earlier draft where they differ.

| # | Finding / decision | Ruling |
|---|---|---|
| R1 | Target-level `needs` vs `clean` (blocking) | **A**: make the narrow core planner fix so target-level `needs` are not attached to `clean` nodes; `clean` stays an independent inverse with no provider/configure/build/pack dependencies, and explicit `clean.requires`/action prerequisites still fail closed. Add core regression tests. This is the sole allowed core behavior change. |
| R2 | Real `run` entrypoints (blocking) | Add a small C++ demo executable `cpp_util_demo` (workspace `cpp_util` selector uses `native_target = "cpp_util_demo"`) and a Rust CLI binary in `rust-core` (`src/main.rs` plus `[[bin]]` metadata or `src/bin/`), so every declared adapter `run` action is real; both also emit the canonical parity result. Keep library/API/SDK exports unchanged. |
| R3 | Hermetic CLI test boundary (high) | `bindings_example.rs` uses a minimal fake `cargo` for `describe`/`plan` probes (no real native toolchains required) and does not claim zero tools; lock-freshness/stale-lock proof uses `clean target:cpp_util --locked --json` with committed lock (after R1, clean on dependent targets also has no prerequisites). |
| R4 | Real smoke workflow (high) | The `bindings` selector in `test-examples-real.sh` uses one shared fresh workspace (keeping committed `polyorch.lock`; removing only `.polyorch`/`.pixi`/`dist`), ordered build/test/pack/run assertions with bounded timeouts, not per-cell rebuilds. The generic cell loop remains for non-web cells; `web_ui` uses bounded server smoke. `--locked` checks use lock-compatible targets, and `--frozen` is attempted only when the environment is already prepared. Missing tools/network stay `BLOCKED`; required tools include `pixi cmake ctest cargo cc c++ node uv pnpm dotnet`, and bindings has a missing-tool self-test. |
| R5 | Link/SDK hardening (high) | `cpp_util` builds with `POSITION_INDEPENDENT_CODE ON`; C/C++ binding `.pc` files advertise `Cflags` only (no `-l` unless a library is installed in that SDK), matching CMake SDK validation; `build.rs` emits `rerun-if-changed` for the SDK archive/headers; Node addon script rebuilds or checks mtime on every build; C# marshals strings with `[MarshalAs(UnmanagedType.LPUTF8Str)]`. Real smoke checks `pack` on the relevant targets. |
| R6 | ABI/Web input contract (medium) | C ABI `polyglot_core_score(NULL, raw)` treats `NULL` as the empty label (documented and tested); `raw` accepts any `i32` and core clamps to `0..100` (so `150` and `-5` are valid parity cases). Web API rejects malformed JSON/Content-Type `415`, non-integer/NaN/Infinity/outside-`i32` raw, NUL label, and oversized body (`400`/`413`); it does not reject in-clamp-range values. |
| R7 | Lock/static validation (medium) | Regenerate `polyorch.lock` only after all targets, manifests, and scripts are final (including `web_ui`), never by hand. Add bindings mutation cases to `scripts/ci/validate-workspace-fixtures.py --self-test` and observe red/green. |
| R8 | C# test semantics (medium) | Accept the offline zero-NuGet test framework boundary: behavioral assertions are executed by `polyorch run target:csharp_binding` (self-checking program); `dotnet test` remains standard adapter behavior and is recorded as build/verb coverage only. Adding NuGet test packages or a custom test action requires a new ruling. Fresh-copy `--locked` for C# is excluded unless restore state is prepared/verified. |
| R9 | Web TS/browser boundary (medium) | Default remains zero-dependency: compile erasable TypeScript with Node 26 `module.stripTypeScriptTypes` pinned by `pixi.lock`; `web/package.json` is module-typed; compiled browser bundle guards auto-init so `ui.test.mjs` can import/mount it in Node with fake DOM. Real-browser smoke via Playwright MCP/manual verification is recorded evidence, not a CI gate; adding `typescript`/Playwright/browser dependencies requires separate approval. |
| R10 | Web server port/run boundary (high/medium) | `web/server.mjs` binds `127.0.0.1:4173` by default, supports `HOST`/`PORT` overrides, and supports writing actual `{host, port, pid}` to a path from `POLYGLOT_WEB_ADDRESS_FILE` for automated discovery. Normal manual run uses the default; unit tests start in-process on port `0`; real smoke launches a bounded child with an explicit free port (or PolyOrch action-binding env) and always kills/cleans the process. Do not depend on ambient env passing through PolyOrch's clean environment. |
| R11 | Post-implementation bindings install request (2026-12-29) | **Superseded by R12**: original Option B first-layer `bindings_dist` CMake distribution target was replaced after user feedback that always-all target `needs` blocks selective build/install and adds target clutter. |
| R12 | Selective task-based build/install composition (2026-12-29) | **Superseded by R13/H1 (implemented locally 2026-12-29).** Historical base: remove `bindings_dist` target/CMake project; use explicit group/native/copy/exec tasks for `build_*`, `pack_*`, and `install_*` combinations over a fixed `dist/install/bindings/` prefix. Selected task DAG only builds needed targets; static named group tasks express subsets (no CLI multi-selector). Task install is artifact staging, not managed install: no `--prefix` override, ledger, whole-tree transaction/rollback, or foreign-prefix confirmation; TUI runs tasks via `task.run`. Preserve core `.so` hardlink handling via `cmake -E copy` and directory leaf reset+copy. No language-adapter install capability or standalone ecosystem package/loader change. |
| R13 | Per-target install actions + thin combination tasks (H1, 2026-12-29; revised after expert-panel review, implemented locally 2026-12-29) | Individual binding install returns to each target's `install` action: native CMake managed install for `cpp_util`/`c_binding`/`cpp_binding`; per-target custom JS action for `rust_core`/`python_binding`/`csharp_binding`/`node_binding`/`web_ui`, bound with binding `args` and `prefix`, reading `POLYORCH_INSTALL_PREFIX`, with per-target `outputs = ['dist/install/bindings/<target>']` and exact-slot/symlink guards. Tasks are only four `kind = "group"` aliases (`install_native`, `install_native_web`, `install_python_csharp`, `install_all`) with `target:<id>#install` needs; all `build_*`/`pack_*`/copy/reset helper tasks are removed. No core/CLI/TUI/schema/diagnostic/lock-format change; custom installs stay outside the D99 managed ledger. Lock is regenerated only after config/script/CMake changes are final. Implemented and verified locally; evidence in `docs/governance/bindings-example-evidence.md`. |

## Workspace Layout

```text
examples/bindings/
├── README.md                              # layout, diagrams, commands, limits
├── polyorch.toml / polyorch.lock
├── pixi.toml / pixi.lock
├── cpp-util/                              # C++ utility library (CMake)
│   ├── CMakeLists.txt
│   ├── CMakePresets.json
│   ├── LICENSE
│   ├── cpp_util.pc
│   ├── include/cpp_util/cpp_util.hpp      # C++ API
│   ├── include/cpp_util/cpp_util_c.h      # C ABI shim for Rust
│   └── src/{cpp_util.cpp,cpp_util_c.cpp,cpp_util_demo.cpp}
├── rust-core/                             # Rust core crate (Cargo)
│   ├── Cargo.toml / Cargo.lock
│   ├── build.rs                           # links cpp_util SDK + libstdc++
│   ├── LICENSE
│   ├── include/polyglot_core.h            # exported C ABI header
│   ├── src/lib.rs                         # cdylib/staticlib/rlib + C exports
│   └── src/main.rs                        # CLI/parity demo for real cargo run
├── bindings/
│   ├── c/                                 # C binding + usage example
│   │   ├── CMakeLists.txt / CMakePresets.json
│   │   ├── polyglot_c.pc
│   │   └── example.c
│   ├── cpp/                               # C++ binding + usage example
│   │   ├── CMakeLists.txt / CMakePresets.json
│   │   ├── polyglot_cpp.pc
│   │   ├── include/polyglot_core.hpp      # thin C++ wrapper over C ABI
│   │   └── example.cpp
│   ├── python/                            # Python binding + usage example
│   │   ├── pyproject.toml / uv.lock
│   │   ├── src/polyglot_core/{__init__.py,_native.py,cli.py}
│   │   ├── examples/example.py
│   │   └── tests/test_binding.py
│   ├── csharp/                            # C# binding + usage example
│   │   ├── PolyglotCSharp.csproj
│   │   ├── packages.lock.json
│   │   ├── PolyglotCore.cs                # P/Invoke + native resolver
│   │   └── Program.cs                     # self-checking usage example
│   └── node/                              # JS/TS Node binding + examples
│       ├── package.json / pnpm-lock.yaml
│       ├── native/addon.c                 # Node-API C addon
│       ├── scripts/build-native.mjs       # node headers + cc, no node-gyp
│       ├── src/index.mjs
│       ├── types/index.d.ts
│       ├── examples/{example.mjs,example.ts}
│       └── tests/binding.test.mjs
├── packaging/                             # static metadata for task installs
│   ├── polyglot_core.pc
│   ├── polyglotBindingsConfig.cmake
│   └── members.json
└── web/                                   # frontend web UI + Node bridge
    ├── package.json / pnpm-lock.yaml
    ├── server.mjs                         # node:http static + JSON API bridge
    ├── scripts/build-web.mjs              # TS -> browser JS in build root
    ├── src/app.ts                         # browser TS UI (fetch API)
    ├── public/{index.html,app.css}
    ├── test/{web.test.mjs,ui.test.mjs}
    └── tsconfig.json
```

## Build-Time Architecture Diagram

```text
cpp_util [cmake]
    │  target:cpp_util#pack
    │  SDK: .polyorch/build/cpp_util/release/install/
    │  include/ + lib/libcpp_util.a + lib/cmake/ + lib/pkgconfig/ + LICENSE
    ▼
rust_core [cargo]
    │  build.rs links cpp_util SDK + libstdc++
    │  outputs: libpolyglot_core.so + rust-core/include/polyglot_core.h
    │
    ├── c_binding      [cmake]  needs ["target:rust_core#build"]
    ├── cpp_binding    [cmake]  needs ["target:rust_core#build"]
    ├── python_binding [python] needs ["target:rust_core#build"]
    ├── csharp_binding [dotnet] needs ["target:rust_core#build"]
    ├── node_binding   [node]   needs ["target:rust_core#build"]
    └── web_ui         [node]   needs ["target:node_binding#build"]

Tasks (polyorch.toml):
    R12 base (historical; superseded by H1 planned):
      build_*/pack_*   group tasks selected target verb subsets
      install_*        group + copy/exec tasks staged fixed dist/install/bindings/
    H1 (planned): build/test/pack/run/clean are target actions only; four
      group tasks install_native / install_native_web /
      install_python_csharp / install_all alias target install actions.
```

Runtime data flow:

```text
C example ─────────────────┐
C++ wrapper/example ───────┤
Python ctypes wrapper ─────┼──► libpolyglot_core.so ──► libcpp_util.a
C# P/Invoke wrapper ───────┤       C ABI exports        C++ helpers
Node-API addon (JS/TS) ────┘
Browser TS/JS UI ──HTTP──► Node web bridge ──► Node-API addon
```

## PolyOrch Target Model

| Target | Adapter | Manifest / selectors | Needs | Purpose |
|---|---|---|---|---|
| `cpp_util` | `cmake` | `cpp-util/CMakePresets.json`, preset `release`, `native_target = "cpp_util_demo"` | none | C++ utility static library, installable SDK, demo executable/CTest/real `run` |
| `rust_core` | `cargo` | `rust-core/Cargo.toml`, package `polyglot_core`, profile `dev` | `target:cpp_util#pack` | Rust core crate (rlib/cdylib/staticlib + CLI binary), C ABI, unit tests/real `run` |
| `c_binding` | `cmake` | `bindings/c/CMakePresets.json`, preset `release`, target `polyglot_c_example` | `target:rust_core#build` | C header usage and executable test/run |
| `cpp_binding` | `cmake` | `bindings/cpp/CMakePresets.json`, preset `release`, target `polyglot_cpp_example` | `target:rust_core#build` | C++ RAII wrapper usage and executable test/run |
| `python_binding` | `python` | `bindings/python/pyproject.toml`, package `polyglot-core-python` | `target:rust_core#build` | Python ctypes binding, pytest, CLI run |
| `csharp_binding` | `dotnet` | `bindings/csharp/PolyglotCSharp.csproj`, profile `Release` | `target:rust_core#build` | C# P/Invoke binding, self-checking run |
| `node_binding` | `node` | `bindings/node/package.json`, package `polyglot-node-binding` | `target:rust_core#build` | Node-API addon, JS + TS examples/tests |
| `web_ui` | `node` | `web/package.json`, package `polyglot-web-ui` | `target:node_binding#build` | Browser web UI + local Node HTTP bridge |


- Workspace defaults follow the tutorial pattern: `env = "dev"` using Pixi,
  `exec = "host"`, `platform_set = "linux"` (`linux-x64`); no OS-hermetic claim.
- `cpp_util` keeps preset `binaryDir` under `.polyorch/build/cpp_util/release`
  and uses default CMake `pack` staging so repeated `pack` calls replace staging
  idempotently instead of failing on an explicit non-empty `out_dir`.
- The C/C++ binding CMake projects install headers, a minimal `add_library`
  CMake export, a license, and relocatable pkg-config metadata whose `.pc` uses
  `Cflags` only (no `-l`, because no library is installed in that SDK) so real
  `pack` passes existing CMake SDK validation; no compiled binding executable
  or workspace path is placed in the SDK.
- **Historical R12 base (superseded by H1 planned):** individual binding
  targets did not configure default install prefixes; any unsupported or unbound
  action stayed disabled with a truthful describe reason. No custom action verb
  is introduced. Per R12, build/pack/install composition was modeled by explicit
  tasks: `build_*`/`pack_*` groups selected target subsets; `install_*` groups
  used fixed-destination copy/exec tasks to stage `dist/install/bindings/`
  (core runtime/header, `cpp-util/`, `bindings/{c,cpp,python,csharp,node,rust,web}/`,
  metadata). There was no always-all target; `clean` remains independent (R1).
  Task install did not use the D99 managed install ledger/prefix/confirmation
  and could leave earlier subset files until replaced or manually removed.
  Under H1 (planned; Follow-Up Plan H1 below), every target gains a configured
  `install` action and tasks are thin combination aliases only.

## Binding Design

- Shared C ABI (header in `rust-core/include/polyglot_core.h`):
  - `uint32_t polyglot_core_abi_version(void)` returns `1`.
  - `uint32_t polyglot_core_score(const char *label, int32_t raw)` calls C++
    `stable_hash` and `clamp` helpers through `cpp_util` and combines them into
    a deterministic result.
  - Per R6, `NULL` label is treated as the empty label; `raw` accepts all `i32`
    values and core clamps to `0..100` (so `150` and `-5` are accepted parity
    cases). Labels are NUL-terminated UTF-8 without embedded NUL; the API
    allocates no caller-owned memory and has no free function.
- C++ utility (`cpp_util`): C++ header API plus `extern "C"` shim compiled with
  `POSITION_INDEPENDENT_CODE ON` into the same static library; installs headers,
  archive, CMake package config, relocatable `.pc` with `-l` matching the
  shipped archive, and license. `cpp_util_demo.cpp` provides the demo/CTest
  executable selected by `native_target = "cpp_util_demo"` for real `run`.
- Rust core (`polyglot_core`): `crate-type = ["cdylib", "staticlib", "rlib"]`
  plus `src/main.rs` CLI binary; `build.rs` locates
  `.polyorch/build/cpp_util/release/install`, emits link search/static
  `cpp_util` + Linux `stdc++` link args, prints `rerun-if-changed` for the SDK
  archive/headers, and fails with an actionable message when the SDK is missing
  (use PolyOrch targets rather than bare `cargo test` for first build). No
  external Rust crates are added.
- Language binding locators find the adapter-owned core library by searching
  `.polyorch/build/rust_core/` for `libpolyglot_core.so`/platform equivalent,
  with an environment override (`POLYGLOT_CORE_LIB`, or addon path override for
  Node). No host absolute path is committed or embedded in SDK metadata.
- C: direct include + link against core shared library; CMake test/run execute
  the usage example.
- C++: `polyglot_core.hpp` thin inline wrapper (`polyglot::abi_version`,
  `polyglot::score`) over the C ABI; usage example uses the wrapper.
- Python: standard-library `ctypes` wrapper in package `polyglot_core`; no new
  runtime dependency; dev test uses pytest following the tutorial pattern;
  `uv.lock` generated by uv; CLI entry point runnable through the adapter.
- C#: .NET 8 console project combines `PolyglotCore` P/Invoke class and
  self-checking `Program.cs`; string parameters use
  `[MarshalAs(UnmanagedType.LPUTF8Str)]` for UTF-8 parity;
  `NativeLibrary.SetDllImportResolver` walks from the assembly location to
  locate `.polyorch/build/rust_core/...`; no external NuGet test packages. Per
  R8, `run` executes the binding self-check; `dotnet test` remains the
  adapter's standard verb behavior (offline-friendly, no test framework
  dependency; build/verb coverage only).
- Node: Node-API C addon (`node_api.h` + host `cc`, no node-gyp or npm
  dependencies) exposes `abiVersion()` and `score(label, raw)`; the native
  build script rebuilds or mtime-checks the addon on every build; JS example
  uses `.mjs`, TS example uses native Node 26 type stripping, types ship in
  `types/index.d.ts`; tests assert JS and TS usage and the binding result.

## Web UI Analysis and Design

### Browser and binding boundary

A Node-API addon (`.node`) loads inside the Node process and is not a browser
module. Therefore the frontend cannot import the TS/JS Node binding directly in
browser code. The recommended approach is a local Node HTTP bridge that imports
the existing TS/JS binding and exposes a small JSON API to a static browser
frontend; the browser UI itself is plain TypeScript compiled to JavaScript and
has no framework or third-party dependency.

Options compared:

| Option | Shape | Pros | Cons / recommendation |
|---|---|---|---|
| **A. Node HTTP bridge + static browser TS/JS UI** (recommended) | Browser UI -> `web/server.mjs` -> `bindings/node` -> Node-API addon -> Rust core | Reuses the existing TS/JS binding; no new toolchain/dependency; clear local trust boundary; testable API and browser surface | Requires the local Node server for the UI; browser does not call Rust directly. Best fit for this example |
| B. Rust-to-WASM browser binding | Browser imports wasm build of Rust core | No server process; direct browser call | Requires a new wasm target/toolchain and binding glue outside current v1 scope; duplicates ABI/export work; reject/defer to a future ruling |
| C. Desktop shell (Electron/Tauri) | Native shell wrapping UI | Can combine native and web UI | Heavy dependency/toolchain, not a browser web UI example; reject |

Long-term evolution: keep the local HTTP JSON contract small and stable; if a
direct browser binding is later demanded, add a separately ruled WASM target
rather than overloading the Node addon or duplicating core logic.

### Web UI architecture diagram

```text
Browser (web/public/index.html + compiled web/src/app.ts -> app.js)
    │  GET /, GET /app.js, GET /api/health
    │  POST /api/score {label, raw}
    ▼
web/server.mjs (node:http, zero npm dependencies, binds 127.0.0.1 by default)
    │  imports ../bindings/node/src/index.mjs
    ▼
Node-API addon polyglot_core.node ──► libpolyglot_core.so ──► libcpp_util.a
```

### Web UI contract and behavior

- `GET /`: serve `web/public/index.html`.
- `GET /app.css`: serve `web/public/app.css`.
- `GET /app.js`: serve compiled browser JS from the adapter build root
  (`.polyorch/build/web_ui/linux-x64/node/static/app.js`), falling back to a
  clear build instruction if missing.
- `GET /api/health`: `{ "status": "ok", "abiVersion": 1 }`.
- `POST /api/score`: accept JSON `{ "label": string, "raw": integer }`; per R6
  accept any JSON integer in `i32` range and let core clamp to `0..100` (so
  `150`/`-5` are valid parity cases), reject malformed JSON/non-integer/NaN/
  Infinity/outside-`i32` raw/NUL label with `400`, wrong content type with
  `415`, oversize body with `413`; return `{ "score": number, "abiVersion": 1 }`
  without leaking internals.
- `web/src/app.ts`: accessible form with label input, integer raw input, submit
  button, status/error region (`aria-live`), result/ABI version display; render
  all server strings with `textContent`; call only relative same-origin API
  paths; no external scripts/assets.
- `web/scripts/build-web.mjs`: strip/transform erasable TypeScript with Node's
  built-in `module.stripTypeScriptTypes` (Node 26 in the pinned Pixi env;
  local probe verified 2026-12-28; keeps only erasable syntax) and write
  browser JS under the adapter build root; `web/package.json` is module-typed,
  and compiled `app.js` guards auto-init so `ui.test.mjs` can import/mount it in
  Node with fake DOM. Package scripts: `build` runs this script, `test` runs
  build + Node integration tests, `start` runs build + HTTP server.
- Server binds `127.0.0.1:4173` by default with `HOST`/`PORT` overrides and an
  optional `POLYGLOT_WEB_ADDRESS_FILE` path receiving actual
  `{host, port, pid}`; normal manual run uses the default, tests use in-process
  port `0`; real smoke launches a bounded child on an explicit free port (or
  PolyOrch action-binding env) and always kills/cleans it.
- Server static handling is an explicit small allowlist (no arbitrary path
  traversal), responses set `Content-Type` and conservative security headers,
  and the process handles SIGINT/SIGTERM cleanly.
- `web/test/web.test.mjs`: starts server on an ephemeral port, checks `/`,
  `/app.js`, `/api/health`, valid `/api/score` result matching the Node binding,
  invalid input `400`, and unknown path `404`; no long-running process leaks.
- Real browser verification uses the local Playwright MCP workflow when the
  implementation task runs: load the page, verify no console errors, submit the
  form, and check the rendered result; if browser QA cannot run, record it as
  unverified rather than PASS.

## Global Constraints

- Branch `next`; no commit/push/tag/release or remote CI claim unless the user
  explicitly requests it. All tracked artifacts English (C4).
- No new core crates, no new Rust dependencies, no schema/diagnostic/lock
  format changes, no weakened gates, and no new `#[ignore]`. The sole core
  behavior change is R1's narrow clean-planning fix (target `needs` omitted for
  `clean`; explicit clean prerequisites still fail closed) with regression tests.
- Native manifests and lockfiles remain authoritative; generate/verify
  lockfiles with tools, never hand-edit: `polyorch.lock`, `pixi.lock`,
  `bindings/python/uv.lock`, `bindings/node/pnpm-lock.yaml`,
  `web/pnpm-lock.yaml`, `rust-core/Cargo.lock`.
- Current example platform scope is Linux x64 (v1); platform-specific `.so`
  lookup is documented and kept behind small loader helpers, not hardcoded
  host paths.
- Existing uncommitted D99 worktree changes may exist; do not overwrite,
  revert, commit, or clean unrelated work.
- Keep generated `dist/` and `.polyorch/` local state out of tracked files;
  update ignore rules narrowly for the new example and leave lockfiles tracked.

## File Structure (Planned Changes)

- New example workspace under `examples/bindings/`:
  - `polyorch.toml`, `polyorch.lock`, `pixi.toml`, `pixi.lock`, `README.md`
  - `cpp-util/`, `rust-core/`, `bindings/{c,cpp,python,csharp,node}/`,
    `packaging/`, `web/` as detailed in Workspace Layout above.
  - `packaging/` holds static metadata (`polyglot_core.pc`,
    `polyglotBindingsConfig.cmake`, `members.json`) copied by task installs;
    task groups stage core runtime/header, member SDKs, native package artifacts,
    prebuilt Node addon and web static output under fixed
    `dist/install/bindings`.
- R1 core clean-planning fix (sole core behavior change):
  - `crates/polyorch-core/src/graph.rs` (or planner helper) -- omit
    target-level `needs` from `target:<id>#clean` nodes while keeping `build`
    and other verb needs and explicit `clean.requires` validation unchanged;
  - regression tests in `crates/polyorch-core/src/graph.rs` and/or
    `crates/polyorch-cli/tests/target_actions.rs` proving dependent target
    clean plans have no prerequisites and explicit clean action prereqs still
    fail closed;
  - record the clarification in `docs/plans/target-actions/DESIGN.md`/plan if
    needed to match implemented behavior.
- Repository integration:
  - `examples/README.md` -- add bindings example section and links.
  - `docs/tutorials.md` -- add focused bindings/web UI walkthrough/link
    (keep existing sections intact).
  - `docs/derived/adapters.md` -- mention the public bindings example where
    adapter/public example surface is listed.
  - `scripts/ci/validate-workspace-fixtures.py` -- validate bindings
    workspace schema, target/native manifest names, lock structures, web
    package presence, task composition definitions/needs/destinations and
    packaging metadata files.
  - `scripts/ci/test-examples-real.sh` -- add `bindings` selector and include
    it in `all`, with required-tool checks and honest `BLOCKED` semantics;
    update self-test expectations if needed.
  - `crates/polyorch-cli/tests/bindings_example.rs` -- new hermetic CLI
    contract test for target inventory, describe/action reasons, plan dependency
    ordering, readonly/no-state behavior, and locked/stale-lock checks.
  - `crates/polyorch-cli/tests/example_log_matrix.rs` -- only if needed for new
    package output names/fake tool behavior; add/refresh
    `tests/golden/log-contract/bindings.json` via the matrix golden writer and
    keep coverage/failure assertions green.
  - `examples/bindings/web/test/web.test.mjs` and
    `examples/bindings/web/test/ui.test.mjs` -- server/API/static integration
    and compiled bundle controller/DOM tests.
  - `.gitignore` -- ignore `/examples/bindings/.polyorch/` local state (keep
    tracked `polyorch.lock` and committed sources).
  - `docs/governance/bindings-example-evidence.md` -- new evidence record for
    commands/results, honest blocked/browser limits, and negative proofs.
  - `docs/governance/logging-contract-evidence.md` and status/evidence files
    only as required for truthful matrix/verification counts; `status.md` must
    stay under its context budget.
  - `docs/plans/README.md` -- add this plan to the index status table.
  - `docs/governance/CONTEXT-BUDGET.md` -- refresh through the budget writer if
    the context-budget gate reports it stale.

## Automated Test and Acceptance Coverage

The example is verified in layers: fast hermetic checks in the normal Rust/gate
suite, a fake-tool all-action matrix for every example target, a real-tool
behavioral smoke with explicit `PASS`/`FAIL`/`BLOCKED` accounting, and dedicated
web server/UI tests. A `PASS` claim requires the automated check below to have
executed; blocked toolchains/browsers are recorded as `BLOCKED`/unverified and
never counted as `PASS`, matching the repository's real-smoke policy.

| Layer | Automated check | What it proves | Execution boundary |
|---|---|---|---|
| Static schema/manifests/locks | `scripts/ci/validate-workspace-fixtures.py` (+ its `--self-test`) + `bash scripts/check.sh --strict` | `bindings-example` schema, Pixi/Cargo/uv/pnpm/dotnet lock structure, package/selector alignment, native manifest paths, explicit `needs` references, web files/scripts, no tracked host absolute paths; docs links/i18n/context gates; bindings mutations planted and caught by self-test | Fast hermetic gate; no native tools needed |
| CLI graph/query/lock contract | new `crates/polyorch-cli/tests/bindings_example.rs` | `list`/`describe` all 9 targets and 8 standard action rows with truthful disabled reasons; `plan` dependency order for `rust_core`, all bindings, and `web_ui` (including transitive `cpp_util#pack`); after R1 `plan target:<id>#clean` has no target-need dependencies while explicit clean action prerequisites still fail; `clean <target> --locked --json` accepts fresh lock (and stale-lock temp copy fails with `POLYORCH_LOCK_INPUT_DIGEST_MISMATCH`); read-only commands use minimal fake cargo for cargo probe and do not write state | `cargo test` fast lane; minimal fake `cargo` only, no real native toolchains |
| All-action log matrix | `example_log_matrix` auto-discovery + new `tests/golden/log-contract/bindings.json` | All 8 targets × 8 standard verbs = 64 cells covered with existing stream/lifecycle/attribution/diagnostic/projection/log-file/owner invariants and golden drift guard; failure-cell/coverage checks stay green | `cargo test` fast lane with fake `cmake`/`cargo`/`uv`/`pnpm`/`dotnet` tools |
| Native build/behavior smoke | `scripts/ci/test-examples-real.sh bindings` (one shared fresh temp workspace retaining committed `polyorch.lock`; self-test retained) | Real `cpp_util` pack/demo/CTest/run, Rust link/test/CLI run, C/C++ ctest+run, Python pytest+run, C# self-check run, Node JS+TS tests/run, pack actions, lock-compatible `--locked` checks, and cross-language score parity on fixed inputs (including UTF-8 label, null/empty label, clamp boundaries); bounded-timeout lifecycle and process cleanup | Real tools via Pixi/`POLYORCH_REAL_TOOL_PATH`; required tools include `pixi cmake ctest cargo cc c++ node uv pnpm dotnet`; missing tools or network are `BLOCKED`; `--require-all` fails if any cell is blocked |
| Web server/API/static integration | `web/test/web.test.mjs` via `polyorch test target:web_ui` | Real Node binding parity for `/api/score`, `/api/health` ABI version, static `/`/`/app.js`/`/app.css`, content types/security headers, explicit route allowlist/path-traversal `404`, method `405`, malformed JSON/wrong content type/non-integer/NaN/Inf/outside-i32/NUL label `400`/`415`/`413`, accepted clamped `150`/`-5`, and clean server shutdown on ephemeral port | Real Node + binding build (runs in real smoke); hermetic server tests use injected fake binding where no native toolchain exists |
| Web UI bundle/controller test | `web/test/ui.test.mjs` via `polyorch test target:web_ui` | Module-typed compiled `app.js` passes syntax check, guards auto-init, exports testable mount/controller logic, updates result/status via `textContent` (no `innerHTML`), handles valid submit, fetch error, and invalid form input with a fake DOM/fetch; build output path is under the adapter build root | Real Node only (erasable TS via pinned Node 26), zero browser/npm dependency |
| Real browser smoke | Local server + Playwright MCP/manual browser check (recorded as evidence or explicitly unverified) | Actual page load, no console errors, form submission, `aria-live` result, and rendered score/ABI version | Not a default hermetic gate; adding automated browser CI would require a separately approved Playwright/browser dependency |

### Concrete automated cases to implement

1. **Workspace static validation** (`validate-workspace-fixtures.py`):
   - schema-validate `examples/bindings/polyorch.toml` and assert the eight
     target ids/adapters/selectors and required `needs` edges;
   - verify all referenced native manifests, `pixi.toml`/`pixi.lock`,
     `rust-core/Cargo.toml`/`Cargo.lock`, `bindings/python/pyproject.toml`/`uv.lock`,
     `bindings/csharp/PolyglotCSharp.csproj`/`packages.lock.json`,
     `bindings/node/package.json`/`pnpm-lock.yaml`, and `web/package.json`/
     `pnpm-lock.yaml` exist and match their selected package/workspace names;
   - assert `web/package.json` has `build`/`test`/`start` scripts and expected
     source/test/public files exist; assert no tracked example lock/manifest
     contains absolute host paths or generated `dist/`/`.polyorch` paths;
   - add bindings mutation cases to the existing `--self-test` (missing
     bindings manifest / mismatched target package / missing web script or
     lock structure) and observe each red then restore.
2. **CLI contract test** (`bindings_example.rs`):
   - provide a minimal fake `cargo` on PATH (for `cargo metadata` probes);
     do not require real native toolchains;
   - `list --json` contains exactly `cpp_util`, `rust_core`, `c_binding`,
     `cpp_binding`, `python_binding`, `csharp_binding`, `node_binding`, `web_ui`;
   - for every target, `describe` returns all eight standard action rows;
     disabled actions carry non-empty reasons; supported verbs match adapter
     capabilities;
   - `plan target:rust_core --json` has `target:cpp_util#pack` before
     `target:rust_core#build`; `plan target:c_binding`/`cpp_binding`/
     `python_binding`/`csharp_binding`/`node_binding` include
     `target:rust_core#build` and transitive `target:cpp_util#pack`;
     `plan target:web_ui` includes `target:node_binding#build` plus transitive
     `target:rust_core#build`/`target:cpp_util#pack`;
   - after R1, `plan target:<id>#clean` has no dependency nodes for targets
     with target-level `needs`; explicit clean `requires` still fails closed
     (existing target-actions guard);
   - task plan subset/isolation: `plan task:install_python` includes core +
     python pack/core-install tasks but not C/C++/C#/Node/Web/rust-crate
     targets; `install_c_cpp` excludes python/csharp/node/web;
     `install_node_web` excludes c/cpp/python/csharp; `install_all` includes all
     required member targets/install tasks; `build_all`/`pack_all` include the
     expected target verbs; task `list` exposes build/pack/install groups;
   - `clean target:cpp_util --locked --json` exits 0 with committed fresh
     lock (and representative dependent target clean after R1);
     mutating a temp copy's `inputDigests.config` yields exit 2 with
     `POLYORCH_LOCK_INPUT_DIGEST_MISMATCH` (negative proof); restore yields
     green;
   - read-only `list`/`describe`/`plan` on a fresh temp copy do not create
     `.polyorch/` (native probes use only the fake cargo).
3. **Hermetic matrix and failure coverage**:
   - `POLYORCH_UPDATE_LOG_GOLDENS=1 cargo test -p polyorch-cli --locked --test example_log_matrix`
     then rerun without update; assert all 64 binding cells present, no stale
     golden cells, failure-cell coverage still matches the matrix contract, and
     package-name fake outputs (`polyglot-node-binding`, web package, C/C++
     executables) are handled without weakening existing examples.
4. **Native real smoke assertions** (one shared fresh temp workspace;
   `.polyorch`/`.pixi`/`dist` removed, committed `polyorch.lock` retained;
   bounded per-step timeout):
   - `polyorch build target:rust_core --json` once and a second time (both exit
     0; second run replaces default pack staging cleanly); `test target:rust_core`
     runs Rust unit tests; `run target:rust_core` executes CLI parity demo;
   - `build`/`test`/`run` for each target return exit 0 and emit the same stable
     machine-readable line (e.g. `polyglot_core: abi=<n> score=<n>`) for fixed
     input pairs; CTest/Python pytest/Node tests/C# self-check and
     `cpp_util_demo` execute real assertions, not only tool exit codes;
   - `pack` succeeds for each target that enables it (CMake binding projects
     include headers, `add_library` CMake config, Cflags-only relocatable `.pc`,
     license; Cargo/uv/pnpm/dotnet packs produce non-empty expected outputs);
     `cpp_util` SDK `-l` matches shipped archive;
   - fixed parity cases include ASCII label `polyglot` with clamped raw `150`,
     negative raw `-5`, empty label, NULL label (C ABI treats as empty), and a
     valid UTF-8 label; expect one deterministic result shared across
     C, C++, Python, C#, JS, TS, and web `/api/score`; parity parser handles
     both plain output and NDJSON `taskLog`/result fields with the stable line;
   - lock-compatible checks use retained committed lock: `clean <target>
     --locked --json` and `build target:rust_core --locked` (fresh C# restore
     state excluded unless prepared); report any skipped/blocked locked cell
     explicitly;
   - web run smoke starts the bounded server child (direct `node server.mjs`
     with explicit free `PORT` and address file, or PolyOrch action-binding
     environment) after `build target:web_ui`, polls `/api/health`, submits
     `/api/score`, checks `/` and `/app.js`, then terminates/kills and cleans
     up the process; it must not hang on the long-running server cell;
   - task composition smoke runs `build_all`/`pack_all`, then
     `install_c_cpp`, `install_python_csharp`, `install_node_web`, `install_all`
     and repeat `install_all`, validating each stage's expected `dist/install/bindings/`
     tree and absence of unrelated subset artifacts; a fresh workspace runs
     `install_python` only and verifies python/core artifacts exist while
     unrelated target build dirs and distribution slots do not; no absolute
     path leaks in metadata; add locked `run task:install_core_metadata
     --locked`;
   - script self-test plants a missing tool path for bindings and asserts
     `BLOCKED` output, `pass=0`, `--require-all` failure, and unknown selector
     rejection; no blocked cell increments `pass`; required tools include
     `pixi cmake ctest cargo cc c++ node uv pnpm dotnet`.
5. **Web API/UI automation**:
   - `web.test.mjs` starts the real server on port 0, asserts `/api/health`,
     `/api/score` parity including accepted clamped `raw=150`/`raw=-5`, NULL
     equals-empty behavior, malformed JSON, wrong content type `415`,
     non-integer/NaN/Inf/outside-`i32`/NUL label `400`, oversized body `413`,
     static/headers/route allowlist `404`/method `405`, `POLYGLOT_WEB_ADDRESS_FILE`
     address discovery format, and clean listener shutdown with no leaked
     handles;
   - `ui.test.mjs` imports the module-typed compiled browser bundle from the
     build root (auto-init guarded) and drives its exported mount/controller
     with a fake DOM/fetch, asserting successful result rendering, `aria-live`
     status/error text, input validation, and absence of `innerHTML`/`eval`;
   - `node --check` on compiled `app.js` fails on syntax/type-strip breakage;
     only erasable TypeScript syntax is used.
6. **Documentation/evidence and negative proofs**:
   - create `docs/governance/bindings-example-evidence.md` recording exact
     commands, real-tool results, blocked rows, browser smoke outcome, and
     negative proofs observed red then restored green;
   - negative proofs (reserve next available evidence numbers, expected N63+):
     stale `polyorch.lock` -> `POLYORCH_LOCK_INPUT_DIGEST_MISMATCH`; remove
     R1 clean-ignore-needs fix -> `plan target:<id>#clean`/clean contract test
     red; remove `rust_core` `needs` edge -> graph/build test red; remove demo
     executable (`cpp_util_demo`/Rust CLI) -> real `run` fails; remove/alter web
     bridge binding or `web_ui` needs -> graph/web test red; change Rust/C++
     score formula without updating parity tests -> binding/unit tests red;
     break `web/server.mjs` input validation -> web API test red; break browser
     UI error rendering/textContent behavior -> UI test red; remove CMake SDK
     metadata (license/header/config/`.pc`) -> real `pack` fails
     `POLYORCH_ADAPTER_CMAKE_SDK_INCOMPLETE`; break C# self-check assertion ->
     real `run target:csharp_binding` fails nonzero. Each proof plants one
     defect, records the failing command/output, restores, and confirms green.

### Acceptance boundary and honesty

- The fast suite proves schema, graph/lock contracts, all-action dispatch/log
  contracts, and static docs/fixtures; it does not prove native compilation.
- The real smoke proves native builds/binding behavior only on hosts where the
  required tools are available; any unavailable tool/network/browser stays
  explicitly `BLOCKED`/unverified and is not listed as passed.
- Default browser coverage is API/DOM-controller automation plus a real-browser
  smoke recorded during verification; automated browser-in-CI requires an
  approved Playwright/browser dependency addition (not part of this zero-dep
  default).
- C# has no external NuGet test framework package in the offline example; its
  `run` executes the self-checking program assertions, while `dotnet test`
  follows the standard adapter behavior. This limit is recorded in evidence.

## Implementation Tasks

Execution order is linear: R1 core clean fix and core C++/Rust entries first,
then language bindings, then web UI, then repository integration and
verification. Do not begin implementation until the user explicitly confirms
this plan (including the web UI bridge design and R1).

### Task T0: R1 clean planning fix

- [x] Implement R1: planner omits target-level `needs` for
      `target:<id>#clean` nodes only; keep target `needs` for build/test/pack/
      run/configure/install/deploy and keep `validate_clean_plan` rejecting
      explicit clean action prerequisites/`clean.requires`.
- [x] Add core regression tests: dependent target `plan ...#clean` has no
      dependency nodes; clean executes without provider/native tool; build plan
      still includes `target:cpp_util#pack`/`rust_core#build`; explicit
      `clean.requires = ["build"]` still fails closed.
- [x] Update target-actions design/plan wording if required so documented clean
      independent-inverse semantics match behavior.

### Task T1: C++ utility library and Rust core crate

- [x] Create `examples/bindings/pixi.toml` (Pixi tools matching the tutorial:
      CMake/Ninja/C/C++ compiler/Rust/Python/uv/Node/pnpm/dotnet SDK), generate
      `pixi.lock` with `pixi lock --offline` (or verify generated lock), and
      set workspace name `bindings-example` consistently.
- [x] Implement `cpp-util/` CMake project: C++ API header `cpp_util.hpp`,
      `extern "C"` shim `cpp_util_c.h`/`cpp_util_c.cpp`, static library
      `cpp_util` with `POSITION_INDEPENDENT_CODE ON`, `cpp_util_demo.cpp`
      demo/CTest executable selected as `native_target = "cpp_util_demo"`, and
      SDK install rules (headers, archive, `install(EXPORT)` package config
      containing `add_library`, relocatable `.pc` with `-l` matching installed
      archive, `share/licenses/LICENSE`); add `CMakePresets.json` with
      `binaryDir` under `.polyorch/build/cpp_util/release`.
- [x] Implement `rust-core/` Cargo package `polyglot_core` with
      `cdylib`/`staticlib`/`rlib` plus `src/main.rs` CLI parity demo,
      `build.rs` SDK lookup/link args for `cpp_util` and `stdc++` with
      `rerun-if-changed` on SDK archive/headers, no external crates, and C ABI
      exports `polyglot_core_abi_version` + `polyglot_core_score`; write C
      header `include/polyglot_core.h`; add unit tests for deterministic score,
      NULL-as-empty-label, and `i32` clamp boundaries; generate `Cargo.lock`.
- [x] Create `examples/bindings/polyorch.toml` with workspace/defaults/env/
      platform set and `cpp_util` + `rust_core` targets
      (`rust_core.needs = ["target:cpp_util#pack"]`), then generate
      `polyorch.lock` through PolyOrch tooling once config exists; verify
      repeated `build target:rust_core` is idempotent (default pack staging).
- [x] Verify real `polyorch build target:cpp_util`,
      `pack target:cpp_util`, `test target:cpp_util`, `run target:cpp_util`,
      `build target:rust_core`, `test target:rust_core`,
      `run target:rust_core`, and failure message when core SDK is absent.

### Task T2: Language bindings and usage examples

- [x] C binding: `bindings/c/` CMake project with header include, core shared
      library link/RPATH discovery, `example.c`, CTest smoke, relocatable SDK
      install metadata (headers, CMake export, Cflags-only `.pc`, license), and
      preset; verify real `pack` passes CMake SDK validation.
- [x] C++ binding: `bindings/cpp/` CMake project with `polyglot_core.hpp`
      wrapper, `example.cpp`, CTest smoke, relocatable SDK install metadata
      (headers, CMake export, Cflags-only `.pc`, license), and preset.
- [x] Python binding: `bindings/python/` package with ctypes loader env
      override + adapter-build-root search, public wrapper API, CLI example,
      pytest test, `pyproject.toml`, and generated `uv.lock`.
- [x] C# binding: `bindings/csharp/` .NET 8 self-checking console example with
      P/Invoke class (`LPUTF8Str` string marshalling), resolver for core `.so`,
      `packages.lock.json` generated/valid for `net8.0`, and usage output;
      verify `run` via the Pixi dotnet toolchain.
- [x] Node binding: `bindings/node/` package with Node-API C addon, native
      build script (node headers + `cc`, rebuild/mtime check each build, writes
      under adapter build root), loader with env override + workspace
      build-root search, JS + TS usage examples, type declarations, tests,
      `package.json`, and generated `pnpm-lock.yaml`; verify real
      build/test/start.
- [x] Add `c_binding`, `cpp_binding`, `python_binding`, `csharp_binding`, and
      `node_binding` targets with `needs = ["target:rust_core#build"]` and
      verify real build/test/run outputs agree on the same deterministic score
      for ASCII, negative/clamped raw `-5`/`150`, empty/NULL label, and UTF-8
      label cases; cover null pointer/clamp boundaries in C ABI/Rust unit
      tests.
- [x] Make each binding's tests assert the binding result internally (CTest,
      pytest, Node tests, C# self-check) so the real smoke checks behavior and
      not only command exit codes; keep Python/Node/C# pack outputs valid.
- [x] Regenerate/provision `polyorch.lock` provisionally after binding targets
      if needed for local locked testing; the final lock regeneration happens in
      T4 after all targets/scripts settle.

### Task T3: Frontend web UI target

- [x] Create `web/` package `polyglot-web-ui` (`"type": "module"`) with
      `server.mjs` (static allowlist + `/api/health` + `/api/score` + R6 bounds/
      validation/security headers/clean shutdown + exported test server helper +
      default `127.0.0.1:4173`, `HOST`/`PORT`, `POLYGLOT_WEB_ADDRESS_FILE`), and
      generated `pnpm-lock.yaml`.
- [x] Add `web/src/app.ts`, `web/public/index.html`, `web/public/app.css`,
      `web/tsconfig.json`, and `web/scripts/build-web.mjs` using Node built-in
      TypeScript stripping (erasable syntax only) to emit browser JS under
      `.polyorch/build/web_ui/linux-x64/node/static/app.js`; keep exports
      testable, guard auto-init for Node import, DOM accessible, requests
      same-origin.
- [x] Add `web/test/web.test.mjs` covering static assets/content types/headers,
      path-traversal allowlist `404`, method `405`, health ABI version, valid
      score parity with the Node binding including clamped `150`/`-5`, empty/
      NULL equivalence, malformed JSON/wrong content type/non-integer/NaN/Inf/
      outside-i32/NUL label `400`/`415`/`413`, address-file output, unknown
      route `404`, and clean server shutdown on ephemeral port 0.
- [x] Add `web/test/ui.test.mjs` that imports module-typed compiled `app.js`
      from the build root and drives its exported mount/controller with a fake
      DOM/fetch: successful result, error/status/`aria-live` text, input
      validation, no `innerHTML`/`eval`, plus `node --check app.js` syntax
      verification.
- [x] Add `web_ui` target (`adapter = "node"`, package `polyglot-web-ui`,
      `needs = ["target:node_binding#build"]`), verify `build`/`test`/`pack`
      via PolyOrch, and document `run target:web_ui` as a long-running local
      server with default loopback and `PORT`/`HOST`/address-file behavior.
- [x] Browser smoke: start the server locally, verify health and UI form
      submission through the UI with Playwright MCP if available, check console
      errors and `aria-live` result; if browser QA cannot run, record honest
      unverified/BLOCKED status. Real-browser CI automation requires separate
      approval of a Playwright/browser dependency (not default).
- [x] Update real smoke to start the bounded web server child on an explicit
      free port after `build target:web_ui`, poll health, verify `/`/`/app.js`/
      `/api/score`, and always terminate/clean the process; never rely on
      ambient env pass-through through PolyOrch clean env.

### Task T4: Repository integration, docs, goldens, and real smoke

- [x] Write `examples/bindings/README.md` with directory tree, build DAG,
      runtime binding diagram, web UI browser/node boundary diagram, target
      table, per-language commands/results, lock/tool prerequisites, and honest
      Linux x64 / offline-C# / long-running-server limits.
- [x] Update `examples/README.md`, `docs/tutorials.md`, and
      `docs/derived/adapters.md`; keep links relative and English (C4).
- [x] Update `scripts/ci/validate-workspace-fixtures.py` with bindings
      schema/native manifest/lock checks, package/selector and web files/scripts
      assertions, tracked-lock absolute-path scan, and bindings mutation cases
      in its `--self-test` (observe red/green).
- [x] Add `crates/polyorch-cli/tests/bindings_example.rs` covering target
      inventory, all standard action rows/disabled reasons, typed `needs` DAG
      ordering (including transitive web_ui/node_binding/rust_core/cpp_util),
      R1 clean-plan behavior/regression, readonly/no-state behavior with a
      minimal fake cargo, and fresh/stale lock checks (`clean target:cpp_util --locked`
      plus representative dependent target).
- [x] Update `scripts/ci/test-examples-real.sh`: add `bindings` selector and
      include in `all`; implement bindings-specific shared fresh workspace flow
      (retain committed `polyorch.lock`, remove only `.polyorch`/`.pixi`/
      `dist`, bounded step timeouts, ordered build/test/pack/run parity
      assertions parsed from stable output/taskLog, bounded web server child
      with explicit free port and cleanup), keep generic non-web cell coverage,
      require `pixi cmake ctest cargo cc c++ node uv pnpm dotnet`, report
      missing tools/network as `BLOCKED`, add bindings missing-tool self-test,
      and never hang on `web_ui:run`.
- [x] After all targets/manifests/scripts (including `web_ui`) are final,
      regenerate `polyorch.lock` with PolyOrch tooling and verify it is fresh;
      do not hand-edit any lockfile.
- [x] Run the log matrix golden workflow:
      `POLYORCH_UPDATE_LOG_GOLDENS=1 cargo test -p polyorch-cli --locked --test example_log_matrix`,
      add `tests/golden/log-contract/bindings.json`, update
      `tests/golden/log-contract/failures.json` only if the failure-cell
      contract changes, and adjust fake tool profiles only where new package
      output names require it; keep all examples/targets/actions coverage and
      failure-cell checks green.
- [x] Update `.gitignore` for `examples/bindings/.polyorch/`; create
      `docs/governance/bindings-example-evidence.md`; update
      `docs/plans/README.md` and refresh
      `docs/governance/CONTEXT-BUDGET.md` via the context-budget writer if
      needed.

### Task T5: Verification and evidence

- [x] Run real Pixi-backed verification for all targets: repeated
      `build target:rust_core`; build/test/pack/run C, C++, Python, C#, JS/TS
      Node; web UI build/test/pack and bounded local server smoke; verify the
      same score output across all languages and web API, UTF-8/empty/clamped
      cases, and no absolute path leaks in committed locks/metadata.
- [x] Run `cargo test --workspace --locked` (including
      `bindings_example` and `example_log_matrix`),
      `cargo fmt --all -- --check`,
      `cargo clippy --workspace --all-targets --locked -- -D warnings`, and
      `bash scripts/check.sh --strict`; fix any gate failures without weakening
      gates (including doc-links, i18n, workspace-fixtures, context-budget,
      schema/diagnostic untouched checks).
- [x] Record negative proofs N63+ in
      `docs/governance/bindings-example-evidence.md`: plant each listed defect
      (stale lock, R1 clean-ignore-needs regression, missing needs edge,
      missing demo executable, broken web bridge/needs, score-formula drift,
      web input-validation break, UI error/textContent break, CMake SDK
      metadata removal, C# self-check mismatch), observe the named automated
      check red, restore, and confirm green.
- [x] Run optional `bash scripts/ci/test-examples-real.sh bindings` and
      `--self-test`; report real tool/network blocks honestly as `BLOCKED` and
      never count them as PASS; report fresh-copy C# `--locked` skip/limit
      honestly. Run real browser smoke via Playwright MCP/manual check and
      record actual result or explicit unverified status.
- [x] Record local verification commands/results and honest limits in
      `docs/governance/bindings-example-evidence.md` and the example README; do
      not claim commit/push/release/remote CI.

### Task T6: Task-based selective build/install composition (R12, supersedes R11)

> **Historical base scope; superseded by Follow-Up Plan H1 (planned 2026-12-29).**
> Checkboxes and evidence are kept for audit; do not re-execute the R12 task shape.

- [x] Remove `bindings_dist` target and `bindings-dist/` CMake project; move
      static metadata to `packaging/` (`polyglot_core.pc`,
      `polyglotBindingsConfig.cmake`, `members.json`).
- [x] Add explicit task composition in `examples/bindings/polyorch.toml`:
      `build_*` and `pack_*` group tasks for core/native/python+csharp/node+web
      and `all`; `install_*` group/copy/exec tasks for core, c/cpp, python,
      csharp, rust, node, web, named combinations, and `install_all` into fixed
      `dist/install/bindings/`. Handle Cargo's hardlinked core `.so` with
      `cmake -E copy`; reset+`cmake -E copy_directory` for SDK directory leaves
      so repeat installs replace non-empty directories without copy-task
      rejection. Task install intentionally has no `--prefix`/managed ledger/
      whole-tree transaction; TUI task execution is `task.run`.
- [x] Update `validate-workspace-fixtures.py` (8 targets; required tasks,
      subset needs, copy destinations/replace, exec outputs/commands, packaging
      metadata + self-test mutations), `bindings_example.rs` (8-target
      inventory, task list, subset plan isolation, build/pack/install_all plans,
      R1 clean, locked clean), matrix golden back to 64 cells, real smoke
      (`build_all`/`pack_all`, staged subset installs, repeat install_all,
      fresh-workspace `install_python` isolation, locked task metadata, tree/leak
      checks), and README/plan/evidence.
- [x] Verify real task install/all/repeat/subset behavior, workspace tests,
      matrix, fixtures self-test, clippy/fmt, and strict governance gates;
      record honest task-install limits (fixed prefix, no ledger/rollback,
      static combinations, earlier subset artifacts persist).

## Acceptance Criteria

> **Historical base-scope criteria (R12).** The task-group/install bullets below
> describe the implemented base scope; Follow-Up Plan H1 (planned) supersedes
> them with per-target install actions and four combination group tasks. The
> H1 Acceptance Criteria are authoritative for H1 implementation.

- `examples/bindings/` is a schema-valid single workspace with eight targets,
  task composition groups, generated `polyorch.lock`, `pixi.lock`,
  `rust-core/Cargo.lock`, `bindings/python/uv.lock`,
  `bindings/node/pnpm-lock.yaml`, and `web/pnpm-lock.yaml`; no host absolute
  paths or generated state are tracked.
- Core build DAG is explicit and real: `cpp_util` pack -> `rust_core` link ->
  all language bindings/web UI via typed `needs`; repeated build is idempotent;
  R1 clean planning fix is covered by regression tests so all declared target
  actions remain usable (`clean` independent of build prerequisites).
- Cpp/Rust demos provide real `run` entrypoints (`cpp_util_demo`,
  `rust_core` CLI); every target's enabled standard verbs execute truthfully
  with no leftover library-only `run` failures.
- Each binding has a real usage example that calls the Rust core through the
  C ABI/addon and asserts/prints the same deterministic score:
  C, C++, Python, C#, JS, and TS (NULL label == empty, clamped raw cases
  included).
- `web_ui` serves an accessible browser UI that calls the Node binding via the
  local HTTP bridge; R6 input contract, API/static/controller tests pass;
  browser smoke is either recorded with evidence or honestly marked
  unverified.
- Task groups compose selective build/pack/install subsets or all; selecting
  `install_python` builds/installs only core+python, `install_c_cpp`,
  `install_python_csharp`, `install_node_web`, and `install_all` behave per
  declared needs; fixed `dist/install/bindings/` tree contains the documented
  artifacts with no metadata path leaks; individual language targets retain
  truthful install-disabled reasons; task-install limits are documented.
- Existing core tests/gates/goldens remain green; matrix includes the new
  workspace; validation and real-smoke scripts know the new selector and keep
  honest `PASS`/`FAIL`/`BLOCKED` semantics.
- Automated test layers in "Automated Test and Acceptance Coverage" exist and
  pass: static fixture/self-test checks, `bindings_example.rs` CLI contract
  with fake cargo, 64-cell matrix/golden, native real-smoke parity assertions,
  web API and UI bundle tests; N63+ negative proofs are observed red then
  restored green and recorded in `docs/governance/bindings-example-evidence.md`.
- No core product schema/diagnostic/gate change except R1's narrow clean
  planning fix, no new Rust dependency, no weakened gate, no new `#[ignore]`,
  and no unrelated worktree edits.

## Verification Matrix

> **Historical base-scope matrix (R12).** H1 replaces the task build/pack/install
> smoke row with per-target install and four combination-task checks; see the
> H1 Automated Tests and Acceptance table.

| Check | Command | Pass criterion |
|---|---|---|
| Workspace schema/fixtures | `python3 scripts/ci/validate-workspace-fixtures.py` | bindings schema/manifest/lock/web/absolute-path checks pass |
| CLI graph/lock contract | `cargo test -p polyorch-cli --locked --test bindings_example` | target inventory, action rows/reasons, needs ordering, readonly, fresh/stale lock cases pass |
| Matrix goldens | `cargo test -p polyorch-cli --locked --test example_log_matrix` | all 64 binding cells discovered/covered, goldens/failure contract match |
| Workspace tests | `cargo test --workspace --locked` | all tests pass, no ignored additions |
| Format/lint | `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets --locked -- -D warnings` | rc=0 |
| Governance gates | `bash scripts/check.sh --strict` | all legs ok/fail=0 |
| Real example smoke | `bash scripts/ci/test-examples-real.sh bindings --self-test`; `bash scripts/ci/test-examples-real.sh bindings` | self-test passes; real cells PASS or honestly BLOCKED; cross-language parity, bounded web run smoke, and task build/pack/install subset/all/repeat/isolation checks pass |
| Web API/UI automation | `polyorch test target:web_ui --json` (or direct `node test/web.test.mjs` + `ui.test.mjs` with real Node binding) | API/static/DOM-controller cases pass, no leaked process |
| Browser smoke | local server + Playwright MCP/manual browser check | page loads, no console errors, form result matches binding (or recorded unverified; real-browser CI needs separate dependency approval) |
| Negative proofs/evidence | `docs/governance/bindings-example-evidence.md` | N63+ planted defects observed red then restored green; honest limits recorded |

## Follow-Up Plan H1: Per-Target Install Actions and Thin Combination Tasks (planned 2026-12-29, revised and implemented 2026-12-29)

> **Status of this follow-up: implemented and verified locally 2026-12-29**
> (planned 2026-12-29; revised after `expert-panel-review` 2026-12-29; user
> authorization received after revision). The base plan above is implemented
> locally; this follow-up is part of the same `bindings-example` plan because
> it changes the same workspace's install/task model. Checkboxes below track
> completed H1 work. Evidence is appended to
> `docs/governance/bindings-example-evidence.md`; no commit/push/release/remote
> CI claim.

**Goal:** Replace the task-based per-artifact install implementation with
per-target `install` actions for every binding target, and reduce tasks to a
small set of thin `group` combination tasks (`install_native`,
`install_native_web`, `install_python_csharp`, `install_all`). Build/test/pack/
run/clean remain target actions only; no `build_*`, `pack_*`, copy/reset helper,
or `bindings_dist` tasks/targets remain.

**Architecture:** CMake targets (`cpp_util`, `c_binding`, `cpp_binding`) use
native CMake install with per-target prefixes under
`dist/install/bindings/<target>/` and the existing D99 managed install
lifecycle. Non-CMake targets (`rust_core`, `python_binding`, `csharp_binding`,
`node_binding`, `web_ui`) bind their standard `install` verb to a custom JS
action (`packaging/install_member.js`) with per-target `outputs` on the action
declaration, member `args` on the target action binding, per-target `prefix`,
and `requires` prerequisites (`pack`, and `build` where needed). Custom install
actions are explicitly outside the managed install ledger (D99 F1 boundary).
Combination tasks are `kind = "group"` with only `needs` references to target
`install` actions; they contain no copy/build/pack implementation.

**Spec:** This document is the plan and analysis record for the bindings
per-target install refactor. It changes only the example workspace config,
installer script, CMake install rules, tests, docs, and evidence; it does not
change core PolyOrch crates, config schema, diagnostics, lock format, CLI query
schema, or TUI code.

### Panel Review Revisions (2026-12-29)

The first H1 draft was revised after the expert panel; the following binding
corrections are now part of the plan:

- Script reads `POLYORCH_INSTALL_PREFIX` (not `POLYGLOT_INSTALL_PREFIX`) via
  `polyorch.task.env`; member selector comes from binding `args`
  (`polyorch.task.args`), because runtime passes `binding.args`, not
  `ActionDecl.args`.
- TUI/describe acceptance is narrowed to existing product capabilities: Target
  Actions/contextual palette show `Install` enabled; TUI Details/describe keep
  their current fields; no new prefix/managed/outputs fields, footer hint
  (`Install i` never exists there today), schema, or CLI/TUI code changes.
- Each custom action declares per-target
  `outputs = ["dist/install/bindings/<target>"]`; the script requires exact
  configured slot equality, rejects every other path/prefix (including sibling
  target slots and the shared parent), rejects symlinked path components before
  writing, and fails closed. Combination tasks use configured per-target
  prefixes; passing global `--prefix` to combination tasks is unsupported and
  fails closed in custom actions.
- Exact per-target artifact trees and `metadata/members.json` installation are
  specified; `web_ui` installs web-only artifacts (node binding installs
  separately); C/C++ `.pc`/CMake config semantics stay include-only (artifact
  staging, not newly claimed relocatable linkability).
- Lock regeneration moves after script/CMake changes (P2 completion), and stale
  script-digest, missing-artifact, partial-failure, wrong-slot, symlink,
  `--locked`/`--frozen`, and combination `--prefix` cases get specific N74-N83
  negative proofs.
- Script failure semantics are stated honestly: preflight validation happens
  before leaf reset; after reset, a failure leaves the target leaf partial or
  empty and existing leaf content is deleted without confirmation (no staging
  swap, no managed rollback). Matrix fake-tool alignment is enumerated.

### Decisions (H1, adopted 2026-12-29; revised after review; implemented locally 2026-12-29)

| # | Decision | Detail |
|---|---|---|
| I1 | Individual install = target action | Each binding target owns its `install` action and its prefix. Target Actions and the contextual Action Palette can trigger it using the existing target action affordance; tasks do not duplicate install logic. No new footer hint or TUI/describe field is added; current TUI Details/describe fields stay truthful and are asserted as-is. |
| I2 | CMake targets use native managed install | `cpp_util`, `c_binding`, `cpp_binding` configure `[targets.<id>.actions.install] prefix = "dist/install/bindings/<id>"`; CMake adapter install prerequisite `pack` and target `needs` remain authoritative; D99 managed ledger/transaction/`--replace`/confirmation stay in force per target prefix. Single-target `--prefix` override remains existing product behavior; combination tasks use configured per-target prefixes and do not support global `--prefix` overrides (custom exact-slot guards fail closed). |
| I3 | Non-CMake targets use per-target custom JS install action | `rust_core`, `python_binding`, `csharp_binding`, `node_binding`, `web_ui` bind standard `install` to a declared custom action backed by one script `packaging/install_member.js`. The `[actions.install_<member>]` declaration has `runtime = "js"`, `script`, per-target `outputs = ["dist/install/bindings/<target>"]`, and no `kind` field. The `[targets.<id>.actions.install]` binding has `action`, `args = ["<target-id>"]`, `prefix = "dist/install/bindings/<target>"`, and same-target `requires` (`["build","pack"]` for `rust_core`/`node_binding`/`web_ui`; `["pack"]` for `python_binding`/`csharp_binding`). The script reads `POLYORCH_INSTALL_PREFIX` and `polyorch.task.args[0]`, validates before writing that args match the member and prefix equals the exact configured target slot, rejects traversal/absolute/sibling/outside paths, and rejects existing symlinked path components using `polyorch.fs.stat`. Custom install is outside managed ledger: no ledger, whole-tree rollback, `--replace`, or foreign-prefix confirmation (D99 F1 boundary). |
| I4 | Tasks are thin combination aliases only | Remove all 44 current tasks (`build_*`, `pack_*`, helper `install_*`/`reset_*` copy/exec tasks) and keep only four `kind = "group"` tasks: `install_native` (cpp_util, c_binding, cpp_binding installs), `install_native_web` (native + node_binding + web_ui installs), `install_python_csharp` (python_binding + csharp_binding installs), `install_all` (all eight target installs). Their `needs` are only `target:<id>#install` entries. `install_native` means the C/C++ CMake SDK targets only; `rust_core` is installed by `install_all` (and directly via target action), not by `install_native`. No build/pack wrapper tasks. |
| I5 | Per-target installed prefixes are coherent artifact staging | Every target installs to `dist/install/bindings/<target>/` per the exact tree map below. Each prefix includes the shared core runtime files it needs plus that member's artifacts, and `metadata/members.json` (updated H1 metadata). `cpp_util` contains only its SDK + metadata (no core runtime) to avoid a dependency cycle (`rust_core` needs `cpp_util#pack`). `web_ui` contains web artifacts only; node binding artifacts install via `node_binding#install`. These are inspectable artifact staging trees, not standalone ecosystem installers; C/C++ `.pc`/CMake config remain include-only as documented (no new relocatable linkability claim), and loaders keep `POLYGLOT_CORE_LIB`/existing overrides without implicit installed-lib search. |
| I6 | Static metadata stays under `packaging/` and lock is regenerated last | `packaging/polyglot_core.pc`, `polyglotBindingsConfig.cmake`, `members.json` (updated to H1 target map and copied to every prefix as `metadata/members.json`), and `packaging/install_member.js` are tracked sources. Installer script digest enters lock scripts input digest. `polyorch.lock` is regenerated only through tooling after all config/script/CMake changes are final (after P2), never by hand and never in P1 before the script exists. |
| I7 | TUI behavior uses existing capabilities only | Target action bars and contextual palette show `Install i` enabled for all eight targets: CMake targets use native managed install; language targets use bound custom JS install actions. Task nodes still support `task.run` only and are combination shortcuts. TUI Details/describe show existing fields only; no prefix/outputs/prerequisites/managed-action marker/footer Install hint is added. Diagram labels match actual UI (`[Build b] [Test t] [Pack p] [Run r] [Install i] [Deploy D]`; disabled controls render dim). |
| I8 | No product/core change | No core crates/schema/diagnostics/lock-format/CLI/TUI code changes; CMake managed install remains the only managed path; custom installs keep their documented non-managed boundary. Any future request to expose prefix/managed/action metadata in describe/TUI or add language-adapter managed install is a separate product plan/ruling. |

### Configuration Contract (H1)

CMake targets (prefix only; adapter install requires pack automatically):

```toml
[targets.cpp_util.actions.install]
prefix = "dist/install/bindings/cpp_util"

[targets.c_binding.actions.install]
prefix = "dist/install/bindings/c_binding"

[targets.cpp_binding.actions.install]
prefix = "dist/install/bindings/cpp_binding"
```

Custom action declaration (per-target `outputs`; no `kind`, no member args here):

```toml
[actions.install_python_binding]
runtime = "js"
script = "packaging/install_member.js"
outputs = ["dist/install/bindings/python_binding"]
```

Target binding (member args belong here; only same-target verbs/actions in
`requires`; existing target-level `needs` stay in `[targets.<id>].needs`):

```toml
[targets.python_binding.actions.install]
action = "install_python_binding"
args = ["python_binding"]
prefix = "dist/install/bindings/python_binding"
requires = ["pack"]
```

Per-target binding matrix:

| Target | Action declaration | Binding args | Binding `requires` | Existing target `needs` (unchanged) |
|---|---|---|---|---|
| `cpp_util` | native CMake install | n/a | adapter pack | none |
| `c_binding` | native CMake install | n/a | adapter pack | `target:rust_core#build` |
| `cpp_binding` | native CMake install | n/a | adapter pack | `target:rust_core#build` |
| `rust_core` | `install_rust_core` | `["rust_core"]` | `["build","pack"]` | `target:cpp_util#pack` |
| `python_binding` | `install_python_binding` | `["python_binding"]` | `["pack"]` | `target:rust_core#build` |
| `csharp_binding` | `install_csharp_binding` | `["csharp_binding"]` | `["pack"]` | `target:rust_core#build` |
| `node_binding` | `install_node_binding` | `["node_binding"]` | `["build","pack"]` | `target:rust_core#build` |
| `web_ui` | `install_web_ui` | `["web_ui"]` | `["build","pack"]` | `target:node_binding#build` |

Task inventory mapping (44 current tasks -> 4 H1 group tasks):

| H1 task | Kind | `needs` (only these) | Replaces base tasks |
|---|---|---|---|
| `install_native` | `group` | `target:cpp_util#install`, `target:c_binding#install`, `target:cpp_binding#install` | `install_c_cpp` minus core/python/etc.; native C/C++ subset |
| `install_native_web` | `group` | `target:cpp_util#install`, `target:c_binding#install`, `target:cpp_binding#install`, `target:node_binding#install`, `target:web_ui#install` | native + node/web subsets (was `install_node_web`) |
| `install_python_csharp` | `group` | `target:python_binding#install`, `target:csharp_binding#install` | `install_python_csharp` subset |
| `install_all` | `group` | all eight `target:<id>#install` | `install_all` plus all `build_*`/`pack_*`/core helper tasks |

Removed task families: all `build_*`, `pack_*`, `install_core*`,
`install_python_wheel/sdist/binding`, `install_csharp_binding`,
`install_rust_binding`, `install_node_addon/package/binding`,
`install_web_package/app/static_package/ui`, `install_cpp_util`,
`install_c_binding`, `install_cpp_binding`, `reset_*`, and every old
`install_core/install_c_cpp/install_python/install_csharp/install_rust/install_node/install_web/install_node_web`
group.

### Workspace Layout Impact

```text
examples/bindings/
├── polyorch.toml                     # target install bindings + 4 group tasks only
├── packaging/
│   ├── polyglot_core.pc              # core runtime metadata copied by installer/CMake
│   ├── polyglotBindingsConfig.cmake  # relocatable CMake config copied to each prefix
│   ├── members.json                  # updated per-target H1 metadata
│   └── install_member.js             # shared QuickJS custom install action script
├── cpp-util/                         # CMake install rules include metadata/members.json
├── bindings/c/                       # CMake install rules include headers + core runtime
├── bindings/cpp/                     # CMake install rules include wrapper + core runtime
├── rust-core/                        # custom JS install: core runtime + .crate
├── bindings/python/                  # custom JS install: core runtime + wheel/sdist
├── bindings/csharp/                  # custom JS install: core runtime + nupkg
├── bindings/node/                    # custom JS install: core runtime + addon + tgz
└── web/                              # custom JS install: core runtime + web artifacts only
```

### Per-Target Installed Tree Map

Common core runtime files (custom targets and CMake C/C++ bindings):

```text
include/polyglot_core.h
lib/libpolyglot_core.so
lib/pkgconfig/polyglot_core.pc
lib/cmake/polyglot_bindings/polyglotBindingsConfig.cmake
share/licenses/LICENSE
metadata/members.json
```

Per-target prefix contents under `dist/install/bindings/<target>/`:

| Target | Prefix contents (in addition to common core runtime, unless noted) |
|---|---|
| `cpp_util` | cpp-util SDK tree: `include/cpp_util/cpp_util.hpp`, `include/cpp_util/cpp_util_c.h`, `lib/libcpp_util.a`, `lib/pkgconfig/cpp_util.pc`, `lib/cmake/cpp_util/cpp_utilConfig.cmake`, `share/licenses/LICENSE`, `metadata/members.json` (no core runtime; avoids dependency cycle) |
| `c_binding` | common core runtime + CMake C binding SDK tree at prefix root: `include/polyglot_core.h` (same header), `lib/pkgconfig/polyglot_c.pc`, `lib/cmake/polyglot_c_binding/polyglotCBindingConfig.cmake`, `share/licenses/LICENSE` |
| `cpp_binding` | common core runtime + CMake C++ binding SDK tree at prefix root: `include/polyglot_core.h` (same header), `include/polyglot_core.hpp`, `lib/pkgconfig/polyglot_cpp.pc`, `lib/cmake/polyglot_cpp_binding/polyglotCppBindingConfig.cmake`, `share/licenses/LICENSE` |
| `rust_core` | common core runtime + `bindings/rust/polyglot_core-0.1.0.crate` |
| `python_binding` | common core runtime + `bindings/python/polyglot_core_python-0.1.0-py3-none-any.whl`, `bindings/python/polyglot_core_python-0.1.0.tar.gz` (no `.gitignore`) |
| `csharp_binding` | common core runtime + `bindings/csharp/PolyglotCSharp.0.1.0.nupkg` |
| `node_binding` | common core runtime + `bindings/node/polyglot_core.node`, `bindings/node/polyglot-node-binding-0.1.0.tgz` |
| `web_ui` | common core runtime + `bindings/web/polyglot-web-ui-0.1.0.tgz`, `bindings/web/static/app.js`, `bindings/web/static/package.json` |

### Architecture Diagram

```text
                           TARGET ACTIONS (single source of member install)
┌──────────────────────────────────────────────────────────────────────────────┐
│ CMake targets (managed D99)                                                   │
│   cpp_util#install ──────► CMake install rules ──► dist/install/bindings/cpp_util/
│   c_binding#install ─────► CMake install rules ──► dist/install/bindings/c_binding/
│   cpp_binding#install ───► CMake install rules ──► dist/install/bindings/cpp_binding/
│   (requires pack -> configure/build; target needs target:rust_core#build)      │
│                                                                                │
│ Non-CMake targets (custom JS action, outside managed ledger)                   │
│   rust_core#install ─────┐                                                     │
│   python_binding#install ├─► packaging/install_member.js ──► dist/install/bindings/<id>/
│   csharp_binding#install │      binding args=[<id>]             (per-target outputs +
│   node_binding#install   │      POLYORCH_INSTALL_PREFIX          core runtime + own artifacts)
│   web_ui#install ────────┘      requires pack (+ build where needed)
└──────────────────────────────────────────────────────────────────────────────┘
                                      ▲
                                      │ needs: target:<id>#install only
┌─────────────────────────────────────┴────────────────────────────────────────┐
│ TASK LAYER (thin combination aliases, kind = "group")                        │
│   install_native          -> cpp_util, c_binding, cpp_binding install actions │
│   install_native_web      -> native + node_binding, web_ui install actions    │
│   install_python_csharp   -> python_binding, csharp_binding install actions   │
│   install_all             -> all eight target install actions                 │
└──────────────────────────────────────────────────────────────────────────────┘

Build/pack/test/run/clean remain target actions; target-level needs and
adapter/action prerequisites expand their own dependency DAG.
No build_*/pack_* tasks, no copy/reset helper tasks, no bindings_dist target.
Combination tasks use configured per-target prefixes; unsupported global
--prefix on combo tasks is not used (custom exact-slot guard fails closed).
```

### Task Dependency Diagram

```text
install_all (group)
 ├─ target:cpp_util#install
 ├─ target:c_binding#install
 ├─ target:cpp_binding#install
 ├─ target:rust_core#install
 ├─ target:python_binding#install
 ├─ target:csharp_binding#install
 ├─ target:node_binding#install
 └─ target:web_ui#install

install_native (group)                install_native_web (group)
 ├─ target:cpp_util#install            ├─ target:cpp_util#install
 ├─ target:c_binding#install           ├─ target:c_binding#install
 └─ target:cpp_binding#install         ├─ target:cpp_binding#install
                                       ├─ target:node_binding#install
install_python_csharp (group)          └─ target:web_ui#install
 ├─ target:python_binding#install
 └─ target:csharp_binding#install

Example expanded target action:
target:python_binding#install (custom JS action, binding args=["python_binding"],
  prefix="dist/install/bindings/python_binding", requires=["pack"])
 └─ target:python_binding#pack
     └─ target:rust_core#build        (target needs)
         └─ target:cpp_util#pack      (target needs)
```

### TUI Diagram

```text
┌─ Workspace ───────────────────────────────┐┌─ Details ───────────────────────────────┐
│ ▽ Targets (8)                             ││ [Configure C] [Build b] [Test t]        │
│   ├─ c_binding [install enabled]          ││ [Pack p] [Run r] [Clean c]              │
│   │   └─ Actions: Configure/Build/Test/   ││ [Install i] [Deploy D]                  │
│   │      Pack/Run/Clean/Install/Deploy    ││                                         │
│   ├─ cpp_binding [install enabled]        ││ selector: target:python_binding          │
│   ├─ cpp_util [install enabled]           ││ kind: target                             │
│   ├─ csharp_binding [install enabled]     ││ adapter: python                          │
│   ├─ node_binding [install enabled]       ││ needs: target:rust_core#build            │
│   ├─ python_binding [install enabled]     ││ action install: idle                     │
│   ├─ rust_core [install enabled]          ││ (existing Details fields only; no        │
│   └─ web_ui [install enabled]             ││  prefix/managed/outputs markers)         │
│                                           ││                                         │
│ ▽ Tasks (4)                               ││                                         │
│   ├─ install_all                          ││                                         │
│   ├─ install_native                       ││                                         │
│   ├─ install_native_web                   ││                                         │
│   └─ install_python_csharp                ││                                         │
├─ Files ───────────────────────────────────┤├─ Logs ──────────────────────────────────┤
│ ▾ dist/install/bindings/                  ││ target:python_binding#install ...       │
│   ├─ cpp_util/                            ││ ...                                     │
│   ├─ c_binding/                           ││                                         │
│   ├─ cpp_binding/                         ││                                         │
│   ├─ rust_core/                           ││                                         │
│   ├─ python_binding/                      ││                                         │
│   └─ ...                                  ││                                         │
└───────────────────────────────────────────┘└─────────────────────────────────────────┘
Footer: existing contextual hints only (no new Install footer hint is added).
```

Notes:
- Target `Install i` is enabled for all 8 targets: CMake targets use native managed
  install; language targets use a bound custom JS install action. Target selection
  remains target-based (`selector: target:<id>`); action state lines use existing
  TUI rendering. No prefix/managed/custom marker is shown in TUI or describe;
  README/config/logs are the reference for those details.
- Task nodes are under `Tasks (4)` and still only support `task.run` (`r`); selecting
  `install_all` runs the eight target `install` actions in DAG order.
- Product-level describe/TUI display of prefix/managed status is explicitly out of
  scope (I8); this diagram must not be used as acceptance for nonexistent fields.

### Install Script Contract (`packaging/install_member.js`)

- `[actions.<id>]` QuickJS action declaration (`runtime = "js"`, workspace-relative
  `script = "packaging/install_member.js"`, per-target `outputs`, no `kind` field,
  no `process` permission; `polyorch.fs` is available). Default QuickJS limits
  apply (60 s timeout, 256 MiB memory, 1 MiB stack, 16 MiB log buffer); the
  ~4.4 MB hardlinked core `.so` fits binary `readFile`/`writeFile`.
- Reads member selector from `polyorch.task.args[0]` (binding `args`, e.g.
  `["python_binding"]`) and prefix from
  `polyorch.task.env.POLYORCH_INSTALL_PREFIX`. Never relies on
  `ActionDecl.args` (runtime does not forward it) or `POLYGLOT_INSTALL_PREFIX`.
- Preflight validation (must fail before any write/reset):
  - member arg is one of `rust_core`, `python_binding`, `csharp_binding`,
    `node_binding`, `web_ui` and matches the configured target slot;
  - normalized prefix is exactly `dist/install/bindings/<target>`; reject empty,
    absolute, traversal (`..`), shared parent `dist/install/bindings`, sibling
    target slot, or anything outside that exact leaf;
  - walk existing components from `dist` through the target leaf with
    `polyorch.fs.stat`; reject if any component is a symbolic link or a
    non-directory where a directory is required (symlinked leaf also rejected);
  - verify all required source artifacts for the target exist and are readable
    before touching the destination (missing pack/build artifact fails closed
    with the previous leaf intact).
- Copy behavior: reset only the exact target leaf (`remove` recursive only on
  `dist/install/bindings/<target>`), recreate directories, copy exact per-target
  tree map files:
  - core runtime header/lib/pc/cmake config/license copied to exact destination
    paths; hardlinked Cargo `libpolyglot_core.so` uses binary
    `readFile`/`writeFile` (avoids multi-link `fs.copy` rejection; no symlink
    following);
  - member pack artifacts from `.polyorch/build/<target>/linux-x64/...` using
    exact paths/globs listed in the tree map; Python install copies only the
    wheel and sdist files, never `.gitignore`;
  - `metadata/members.json` copied to each prefix.
- Failure/overwrite semantics (honest custom boundary): there is no staging or
  atomic swap; validation failures occur before reset and leave the prior leaf
  intact; once reset begins, a copy failure leaves the target leaf partial or
  empty, and repeating install resets and retries idempotently. Existing
  foreign/modified files inside the configured target leaf are deleted without
  confirmation (no D99 ledger/`--replace`/journal). Never touches other target
  prefixes or CMake ledger state.
- Script source changes are covered by lock `scripts` input digest; lock must be
  regenerated after script/CMake finalization. Honest limit: existing lockfile
  behavior hashes a missing script as empty bytes, so lock freshness detects
  content changes once the script exists but is not a separate existence check.

### Automated Tests and Acceptance

> **Historical H1 baseline assertions.** Where Follow-Up Adjudication rulings
> 1-12 supersede a row below (tree map/core runtime presence, metadata copies,
> web staging contents, describe/TUI fields, no-product-change scope), the
> follow-up implementation must update these tests per the Follow-Up Rulings
> Review matrix rather than preserve contradictory assertions.

| Layer | Check | Required coverage |
|---|---|---|
| Config/fixtures | `scripts/ci/validate-workspace-fixtures.py` (+ `--self-test`) | 8 targets; CMake install prefixes (`dist/install/bindings/<id>`); custom action declarations (`runtime="js"`, `script`, exact per-target `outputs`, no `kind`); bindings (`action`, `args`, exact `prefix`, same-target `requires` only; reject cross-target need in `requires`); exactly four group tasks (`install_native`, `install_native_web`, `install_python_csharp`, `install_all`) with `target:<id>#install` needs only; no `build_*`/`pack_*`/helper install/reset tasks; no `bindings_dist`; packaging script/config files and updated `members.json` exist; lock file free of host paths; lock freshness |
| CLI contract | `crates/polyorch-cli/tests/bindings_example.rs` | `list` exposes 8 targets and exactly 4 tasks; `describe` shows `install` enabled for all 8 targets using existing action row fields (`id`, `actionId`, `enabled`, `reason`, `prerequisites`) and no new fields; `plan target:<id>#install` includes required pack/build action prerequisites and target needs; `plan task:install_all` includes all eight target install nodes; subset combos include only selected target install nodes and their DAG prerequisites; `clean` remains independent; lock scripts-digest freshness and stale-script rejection; `--locked` install plan/execute behavior; existing target/web/parity tests stay green |
| Matrix/log goldens | `example_log_matrix` + `bindings.json` | 8 targets × 8 verbs = 64 cells; install cells execute as enabled actions (CMake targets run fake cmake install; language targets execute the custom JS script with fake artifacts). Enumerated fake updates: fake cargo build creates `debug/libpolyglot_core.so` and pack creates `package/polyglot_core-0.1.0.crate`; fake uv creates `dist/polyglot_core_python-0.1.0-py3-none-any.whl` and `.tar.gz`; fake dotnet creates `pack/PolyglotCSharp.0.1.0.nupkg`; fake pnpm creates node `polyglot_core.node` + `polyglot-node-binding-0.1.0.tgz` and web `static/app.js` + `static/package.json` + `polyglot-web-ui-0.1.0.tgz`; align script expected paths/globs with these and real artifact names; re-run tutorial/dependencies/root goldens if shared fakes change; refresh `bindings.json` golden |
| TUI/CLI action tests | existing `tui_exec`/`tui_fullscreen` patterns + bindings-specific assertions | Target action model marks Install enabled for all 8 targets (existing action row fields only); task nodes remain `task.run` only; TUI Details use existing fields only (no assertions for prefix/outputs/managed/action-markers/footer Install); CMake managed install preflight/confirmation regression for a bindings CMake target (confirm/cancel/`--replace` at configured prefix); custom JS install preflight skips managed confirmation (non-managed boundary) |
| Real native smoke | `scripts/ci/test-examples-real.sh bindings` | Default-mode fresh workspace: every target `install target:<id> --json` individually, repeat installs, per-target tree checks per tree map (each prefix only its own artifacts, no cross-target leaks); CMake managed repeat/foreign/modified behavior at per-target prefixes with `--replace`; custom repeat idempotent; custom wrong-slot/outside/traversal prefix fails closed before write (sibling/CMake prefix unchanged); symlinked prefix component fails closed; missing required artifact fails closed leaving previous leaf intact; `run task:install_native`, `install_native_web`, `install_python_csharp`, `install_all` produce expected unions; subset isolation; `install_all` plan includes all; locked install with fresh lock and stale script digest rejection; `--frozen` attempted only with prepared environment and writes only declared outputs (otherwise honest BLOCKED); keep target build/test/pack/run and bounded web smoke; no blocked counted as pass |
| Negative proofs | evidence N74-N83 (exact IDs/commands) | N74 remove custom install action binding -> describe install disabled/expected reason + contract test red; N75 remove binding `requires=["pack"]` -> plan prerequisite test red; N76 remove `target:install_python_binding#install` from `install_python_csharp` needs -> fixture/plan red; N77 `--prefix dist/install/bindings/cpp_util` on `python_binding#install` -> preflight guard red, cpp_util prefix unchanged; N78 outside-root/traversal prefix -> fail closed red; N79 symlink at `dist/install/bindings/python_binding` or parent -> script guard red; N80 modify `packaging/install_member.js` -> `clean target:cpp_util --locked --json` (or locked install) fails `POLYORCH_LOCK_INPUT_DIGEST_MISMATCH`, restore + regenerate green; N81 remove CMake `prefix` from `cpp_util` -> describe install disabled/expected reason red; N82 remove required pack artifact -> preflight fails closed, previous leaf intact; N83 `install task:install_all --prefix <shared/wrong>` -> custom guard fails closed, no cross-target overwrite; restore each green |
| Gates | cargo tests/fmt/clippy, `bash scripts/check.sh --strict`, docs/i18n/context, lock freshness | All green; no weakened gates; no new core/CLI/TUI/schema change or new dependency; no new `#[ignore]` |

### Implementation Tasks

#### Task P1: Workspace config and task surface

- [x] Update `examples/bindings/polyorch.toml`:
  - add `[targets.cpp_util.actions.install]`,
    `[targets.c_binding.actions.install]`, and
    `[targets.cpp_binding.actions.install]` with prefixes
    `dist/install/bindings/<id>`;
  - add `[actions.install_rust_core]`, `install_python_binding`,
    `install_csharp_binding`, `install_node_binding`, `install_web_ui`
    declarations with `runtime = "js"`, `script = "packaging/install_member.js"`,
    per-target `outputs = ["dist/install/bindings/<id>"]` (no `kind`, no member
    `args` on the declaration);
  - bind each language target `[targets.<id>.actions.install]` with `action = "install_<member>"`,
    `args = ["<id>"]`, `prefix = "dist/install/bindings/<id>"`, and `requires`
    (`["build","pack"]` for `rust_core`/`node_binding`/`web_ui`; `["pack"]` for
    `python_binding`/`csharp_binding`); keep existing `targets.<id>.needs`
    unchanged (do not put cross-target needs in `requires`);
  - remove all 44 existing tasks (`build_*`, `pack_*`, helper install/reset tasks)
    and add only the four `kind = "group"` combination tasks with
    `target:<id>#install` needs per mapping above.
- [x] Do **not** regenerate `polyorch.lock` yet; P2 completes config/script/CMake inputs first.

#### Task P2: Installer script, CMake rules, metadata, and lock

- [x] Implement `packaging/install_member.js` per Install Script Contract
  (binding `args` member selection, `POLYORCH_INSTALL_PREFIX`, exact-slot/symlink
  preflight, verify required sources before reset, leaf reset/copy exact tree map,
  hardlinked core `.so` binary copy, Python explicit files/no `.gitignore`,
  hidden-constraint honest failure semantics).
- [x] Update `bindings/c/CMakeLists.txt` and `bindings/cpp/CMakeLists.txt` install
  rules to add common core runtime files at exact destinations:
  `lib/libpolyglot_core.so` (using discovered `CORE_LIB`), `lib/pkgconfig/polyglot_core.pc`,
  `lib/cmake/polyglot_bindings/polyglotBindingsConfig.cmake`, and
  `metadata/members.json` (keep existing headers/configs/licenses/pc files;
  deduplicate same destination paths such as the shared header/license where
  already installed; keep CMake SDK completeness validation green). Update
  `cpp-util/CMakeLists.txt` to
  install `packaging/members.json` to `metadata/members.json` only (no core
  runtime; avoids cycle).
- [x] Update `packaging/members.json` to the H1 per-target layout (target ids,
  per-target prefixes, artifact list; remove `bindings_dist` and old tree paths);
  keep `polyglot_core.pc`/`polyglotBindingsConfig.cmake` consistent. Keep C/C++
  `.pc`/CMake config include-only semantics documented (no new linkability claim).
- [x] After P2 files are final, regenerate `examples/bindings/polyorch.lock`
  through PolyOrch tooling only; verify fresh lock and locked checks, including
  action script digest and CMakeLists native lock inputs.

#### Task P3: Tests, fixtures, goldens, and TUI acceptance

- [x] Update `validate-workspace-fixtures.py` checks and self-test mutations for
  CMake prefixes, custom action declarations/bindings/args/requires/outputs/prefix,
  exact-slot and task inventory mapping, four combination tasks, absence of removed
  tasks, packaging files/members.json, and lock checks.
- [x] Update `bindings_example.rs` inventory/describe/plan/task isolation/lock
  tests as listed in Automated Tests; assert only existing describe/action fields.
- [x] Update `example_log_matrix` fake tools per enumerated list and refresh
  `tests/golden/log-contract/bindings.json` (64 cells; install enabled); re-run
  other example goldens if shared fake changes.
- [x] Add/extend TUI/CLI action tests: Install enabled on all eight target action
  lists, task.run-only task nodes, existing Details fields only, CMake managed
  install confirmation/replace regression, custom non-managed preflight behavior.
- [x] Update `scripts/ci/test-examples-real.sh bindings` to run per-target
  installs, repeats, per-target tree map checks, wrong-slot/outside/symlink/
  missing-artifact fail-closed cases, managed CMake replace/foreign regression,
  four combination tasks and subset isolation, locked/frozen cases, and existing
  target/web/parity smoke; keep honest PASS/FAIL/BLOCKED policy.

#### Task P4: Docs, evidence, negative proofs, and gates

- [x] Update `examples/bindings/README.md`, `examples/README.md`,
  `docs/tutorials.md`, `docs/derived/adapters.md` with per-target Install
  UI/commands, per-target prefix tree map, custom-vs-managed boundary,
  exact-slot/symlink/overwrite limits, four combination tasks and 44-to-4 mapping,
  and removed-task list. Review `docs/derived/cli.md` for consistency with
  existing custom-action install env/prefix behavior (no new UI/describe fields
  claimed). Do not edit product docs to claim nonexistent TUI fields.
- [x] Update this plan to mark R12/base task-install criteria historical and H1
  current; update `docs/plans/README.md` row and status/test count references
  after the final run (resolve stale 794 vs 799 count if still present). Do not
  rewrite completed-plan checkboxes/evidence; append H1 evidence to
  `docs/governance/bindings-example-evidence.md`.
- [x] Record N74-N83 negative proofs with exact commands/red outputs/restore
  green in `docs/governance/bindings-example-evidence.md`; update honest limits
  (custom no-ledger destructive reset, partial failure, TUI lacks prefix/managed
  display, missing-script hash-empty lock limit, include-only `.pc`/CMake config,
  no installed-lib auto-search, QuickJS default limits, Linux x64 scope).
- [x] Run `cargo test --workspace --locked`, `bindings_example`,
  `example_log_matrix`, fmt/clippy, `scripts/ci/validate-workspace-fixtures.py`
  self-test, `test-examples-real.sh bindings --self-test` and full bindings run,
  and `bash scripts/check.sh --strict`; record exact results and honest limits.
- [x] Update context budget inventory and plan index after docs changes; do not
  commit/push.

### Acceptance Criteria

- Every binding target exposes an enabled `install` action in `describe`/TUI
  action lists using existing fields; CMake targets use native managed install
  with distinct per-target prefixes; language targets use per-target custom JS
  install actions with binding `args`, per-target `outputs`, exact configured
  prefix, and same-target `requires` prerequisites; no target install is
  implemented in a task and no CLI/TUI/describe/schema change is required.
- Tasks are exactly four thin `kind = "group"` combination aliases
  (`install_native`, `install_native_web`, `install_python_csharp`,
  `install_all`) whose needs are target install actions only; all
  `build_*`/`pack_*`/helper install/reset tasks and `bindings_dist` are gone.
- Individual install and combination installs produce the documented exact
  `dist/install/bindings/<target>/` trees, are repeatable (CMake managed replace;
  custom preflight+leaf reset/copy), preserve core runtime artifacts, reject
  prefixes outside the exact target slot (including shared root/sibling/traversal),
  reject symlinked prefix components, and fail closed before write on wrong
  prefix/symlink/missing artifact. After reset copy failure may leave the target
  leaf partial/empty and deletes prior leaf content without confirmation (documented
  custom limitation).
- Build/test/pack/run/clean and target `needs` DAG behavior remain intact;
  existing web smoke, parity checks, lock freshness, stale-script rejection and
  strict governance gates pass.
- Custom install limitations (no managed ledger/transaction/confirmation,
  destructive leaf reset, no staging swap; missing-script lock hash behavior) and
  artifact-staging/loader/include-only-pc limits are documented; no core product
  schema, diagnostics, lock format, CLI or TUI change.

### Risks and Open Decisions

- **Custom install boundary:** per-target custom JS install gives TUI Install
  buttons and single-member semantics but is outside D99 managed ledger and has
  destructive reset/no rollback; if product-grade managed language install is
  required, a separate H2 adapter install plan is needed.
- **Prefix override:** CMake managed targets accept arbitrary workspace-relative
  `--prefix` for single-target invocations; custom targets accept only the exact
  configured target slot and fail closed otherwise. Combination tasks use
  configured per-target prefixes; passing a global `--prefix` to a combination
  task is unsupported and custom actions fail closed (no cross-target or managed
  prefix overwrite).
- **Core runtime duplication:** each per-target prefix except `cpp_util` includes
  the core runtime files it needs; this duplicates a small `.so`/header per
  binding but keeps individual installs coherent and avoids a `cpp_util` ->
  `rust_core` cycle. A shared core-only prefix can be revisited later.
- **Script failure semantics:** preflight failures leave the previous leaf
  intact; failures after reset can leave the target leaf partial/empty and
  existing leaf contents are removed without confirmation. Staging/transactional
  custom installs would require a future ruling.
- **TUI presentation:** TUI/describe show only existing fields and no prefix/
  managed-action marker (I8); users find those in config/README/logs. Exposing
  them is a future product task.
- **Matrix fake tools:** install-enabled language cells execute the custom script
  in the hermetic matrix; fake tool artifact paths/names must be aligned without
  weakening real-tool smoke or silently changing other example goldens.
- **Lock edge:** lock `scripts` digest includes action scripts, but an absent
  script is hashed as empty bytes by existing behavior; lock freshness is not a
  separate file-existence check.

## Follow-Up Adjudication Ledger (2026-12-29; in progress)

> User-adjudicated follow-ups after the dist-structure expert panel. **All 12
> rulings below are recorded and implemented locally 2026-12-29; current
> workspace code includes the follow-up changes and evidence.** Review findings
> and the automated-test/acceptance/gate coverage matrix are in "Follow-Up
> Rulings Review: Automated Tests, Acceptance, and Gates" below.

| # | Topic | Status | Ruling / current proposal |
|---|---|---|---|
| 1 | Overall output shape: per-target staging vs release aggregate tree | **Ruled 2026-12-29** | **B**: keep `dist/install/bindings/<target>/` as internal staging and add a separate release/publish aggregate tree; do not treat staging as self-contained distribution. |
| 2 | Core runtime placement/duplication | **Ruled 2026-12-29** | **C**: only prefixes that actually consume the core runtime (`c_binding`, `cpp_binding`) carry it in staging; language/web/rust staging prefixes carry only their member artifacts; release layer decides/embeds native per ecosystem. `cpp_util` stays core-free (cycle exception). |
| 3 | Consumer repair scope | **Ruled 2026-12-29** | **B**: fix the C/C++ SDK contract now (CMake config package names/dirs, exported target linkage to core, `ConfigVersion`, SONAME/versioned symlink, pkg-config naming/Libs/Cflags, consume-from-prefix smoke); defer Python/C#/Node/Web/Rust consumable packaging to the release layer. |
| 4 | Metadata and licenses | **Ruled 2026-12-29** | **A**: stop copying decorative `metadata/members.json` into every prefix; keep `sdk-manifest.json` as CMake-managed-install metadata and document it as CMake-only; fix per-target/transitive license files; generate release manifests/checksums/SBOM after final artifacts exist in the release layer. |
| 5 | Binary hygiene and leak scanning | **Ruled 2026-12-29** | **A**: strip/release-build installed native binaries, use relative `$ORIGIN` RUNPATH (no workspace absolute RPATH), and extend validation to scan ELF/Node/DLL/archives for workspace path leaks; update evidence claims accordingly. |
| 6 | Stale `dist` cleanup UX (CLI/TUI confirmation, force flag) | **Ruled 2026-12-29** | **C-dedicated**: add a separate explicit cleanup operation/command (not a prompt inside ordinary per-target install); ordinary install remains fail-closed on legacy layout. Its interaction/flag details are Adjudication 7. |
| 7 | Cleanup operation interaction and force policy | **Ruled 2026-12-29** | **A**: dedicated descriptive long opt-in flag + TTY interactive prompt default No + TUI confirmation modal default Cancel + non-TTY/JSON/CI fail-closed with structured error if flag missing; no generic `-f`/`--force`; `--dry-run` preview; `--frozen`/`--locked` default fail-closed. |
| 8 | Cleanup command entry, scope, and permission boundary | **Ruled 2026-12-29** | **A**: new dedicated top-level cleanup command/subcommand owning `dist/install/bindings` legacy entries only; never deletes current 8 target prefixes or unknown/foreign entries (unknown fails closed with listing); dry-run shows delete/keep sets; TUI exposes same operation/modal; keeps `clean` build-only invariant. |
| 9 | Web install layout (deployable static/server bundle vs static fragment) | **Ruled 2026-12-29** | **A**: `web_ui` staging contains complete frontend build output (`index.html`, `app.css`, `app.js`, appropriate minimal manifest) + `server.mjs`; remove source-only `.tgz` from staging; no core/addon duplication (API uses separately installed node binding via documented env override or release-layer assembly). |
| 10 | Multi-platform/version namespace and naming | **Ruled 2026-12-29** | **A**: keep staging flat `dist/install/bindings/<target>/` and target ids stable for v1; derive/centralize hardcoded platform/version/profile/source-path literals as implementation cleanup; put platform/version segments and canonical public naming/layout in the release aggregate tree (`dist/release/bindings/<platform>/<version>/...`); staging assumes one active platform/version at a time. |
| 11 | TUI/`describe` visibility of prefix and managed/custom install state | **Ruled 2026-12-29** | **A**: add optional additive read-only install metadata fields to `describe` action rows (prefix, install mode managed/custom, destructive-reset/risk flag; exact names in implementation plan) and show the same metadata in TUI Details/action summary before Install; keep all existing fields/semantics, update query schema/tests/docs; no new TUI action or install behavior change. |
| 12 | Release aggregate layer native delivery model | **Ruled 2026-12-29** | **A**: release layer produces per-ecosystem self-contained publishable packages (Python platform wheel with bundled core + `$ORIGIN` RPATH + sdist; C# nupkg with `runtimes/linux-x64/native/`; Node package with addon/native; buildable Rust crate; complete Web static+server; working C/C++ SDK prefix) plus release manifest/checksums/licenses/SBOM generated after final artifacts; optional convenience monolithic archive may be layered on top, not replace per-ecosystem packages. |

### Ruled Adjudication 6: Stale `dist` cleanup UX (C-dedicated, 2026-12-29)

**Ruling: C-dedicated.** Add a separate explicit cleanup operation/command that
owns stale/legacy `dist` cleanup; do not put a destructive root-delete prompt
inside ordinary per-target `install`. Ordinary install detects known legacy
layout and fails closed, pointing users to the cleanup operation. The cleanup
operation must cover CLI/TUI interaction explicitly (Adjudication 7), including
safe defaults, non-interactive fail-closed behavior, explicit force/confirm
semantics, and tests.

Rejected alternatives: **B** (fail-closed only + manual cleanup) was the
recommended short-term fallback but user chose full interactive cleanup
operation; **C-now** (prompt/force inside ordinary target install) remains
rejected because JS actions cannot prompt, TUI workers are non-interactive, and
single-target installs must not gain root-delete ownership over other targets.

### Ruled Adjudication 7: Cleanup operation interaction and force policy (A, 2026-12-29)

**Ruling: A.** The dedicated cleanup operation uses a descriptive long opt-in
flag (e.g. `--clear-stale-dist` / `--reset-staging-root`, exact name chosen in
the implementation plan) rather than generic `-f`/`--force`; CLI TTY shows a
preview of affected legacy entries and prompts `[y/N]` with default No; TUI
offers an explicit cleanup action with a confirmation modal defaulting to
Cancel and listing impacted entries; non-TTY/`--json`/CI without the explicit
flag fails closed with a structured diagnostic and non-zero exit; `--dry-run`
preview is supported; `--frozen`/`--locked` default fail-closed unless a later
explicit ruling permits cleanup. Existing D99 managed install confirmation
patterns are the repo precedent.

### Ruled Adjudication 8: Cleanup command entry, scope, and permission boundary (A, 2026-12-29)

**Ruling: A.** Add a dedicated top-level cleanup command/subcommand owning only
known legacy entries under `dist/install/bindings` (R12 signatures such as
`bindings/`, `cpp-util/`, root `include/lib/share/metadata`, legacy
`members.json` containing `bindings_dist`). Current 8 target prefixes and
unknown/foreign entries are never deleted; unknown entries fail closed with a
listed reason; `--dry-run` shows delete/keep sets; TUI exposes the same
operation and modal; existing `clean` remains build-only. Exact command name and
legacy signature maintenance are implementation-plan details.

### Ruled Adjudication 9: Web install layout (A, 2026-12-29)

**Ruling: A.** `web_ui` staging contains a complete frontend build output
directory (`index.html`, `app.css`, `app.js`, appropriate minimal manifest/no
fake 18-byte manifest) plus `server.mjs`; remove the source-only `.tgz` from
staging (source remains in repo; publishable web packaging belongs to release
layer); do not include Node addon or core runtime in `web_ui` (consistent with
Adjudication 2 C/3 B); document API server dependency on separately installed
node binding via `POLYGLOT_NODE_ADDON`/`POLYGLOT_CORE_LIB` or release-layer
assembly.

### Ruled Adjudication 10: Multi-platform/version namespace and naming (A, 2026-12-29)

**Ruling: A.** Keep staging flat `dist/install/bindings/<target>/` and
`cpp_util`/`web_ui` target ids stable for v1; replace hardcoded
`linux-x64`/`0.1.0`/`cargo/debug` path literals with derived values or
centralized constants as implementation cleanup; keep nested per-target member
paths for v1 unless needed; put platform/version segmentation and canonical
public naming/artifact layout in the release aggregate tree (e.g.
`dist/release/bindings/<platform>/<version>/...`, exact names decided in
implementation). Staging documents one active platform/version at a time;
source-dir/target-id naming differences are documented mappings, not renames.
Implementation remains pending as with rulings 1-9.

### Ruled Adjudication 11: TUI/`describe` visibility of prefix and managed/custom install state (A, 2026-12-29)

**Ruling: A.** Expose read-only install metadata in both machine and interactive
surfaces: add optional additive fields to `describe` action rows (e.g. target
prefix, install mode `managed` vs `custom`, destructive-reset / replacement-risk
flag; exact field names/schema shape fixed in implementation plan), and render
the same metadata in TUI Details/action summary before `Install i` is triggered.
Keep all existing fields and semantics unchanged, update `schemas/query.schema.json`
(additive optional fields, strict consumers refresh schema), golden/contract
tests and `docs/derived/cli.md`; do not add a new TUI action or change install
behavior. This is a product-level follow-up (requires implementation planning),
not part of the already-implemented H1 baseline.

**Adjudications 1-11 (2026-12-29) are ruled and recorded in this ledger;
implementation remains pending. Adjudication 12 (release aggregate layer native
delivery model) is now open.** The current workspace code and evidence remain
at the implemented H1 baseline until implementation begins.

### Ruled Adjudication 12: Release aggregate layer native delivery model (A, 2026-12-29)

**Ruling: A.** The release aggregate layer produces per-ecosystem
self-contained publishable packages plus release metadata generated from the
final artifacts: Python platform-tagged wheel (bundled core runtime with
`$ORIGIN` relative RPATH) and sdist; C# `.nupkg` with
`runtimes/linux-x64/native/`; Node package with prebuilt addon/native runtime;
buildable/declared-dependency Rust crate; complete Web static directory +
server/adapter package; working C/C++ SDK prefix (discoverable CMake configs,
linkable target, ConfigVersion/SONAME/pkg-config fixes); release manifest,
checksums, license inventory, SBOM generated after final packaging. A
convenience monolithic archive may be produced from the same validated packages
as an optional extra, not as a replacement for per-ecosystem packages. Exact
packaging tooling/filenames and platform-matrix tooling follow in implementation
planning.

**All 12 adjudications (2026-12-29) are now ruled and recorded in this ledger.
Implementation remains pending; current workspace code/evidence remain at the
implemented H1 baseline.**

## Follow-Up Rulings Review: Automated Tests, Acceptance, and Gates (2026-12-29)

> **Status: coverage matrix implemented locally 2026-12-29; see evidence for
> observed tests/cells and negative-proof sampling.** This section closes the
> review question "do rulings 1-12 have matching automated tests, acceptance
> criteria, and gates?" Every ruling has a named
> acceptance surface, hermetic tests, real-tool/consumer tests where applicable,
> proposed negative proofs (next IDs after N83), and gate/evidence ownership.
> During implementation each proposed negative proof must be observed red on a
> planted defect and green after restore, and evidence appended to
> `docs/governance/bindings-example-evidence.md`.

### Review Findings (gaps to close during implementation)

1. **Existing H1 test/acceptance assertions conflict with ruled changes** in
   several places: H1 tests require core runtime in every prefix except
   `cpp_util` (vs ruling 2 C: only `c_binding`/`cpp_binding` carry it), require
   `metadata/members.json` copies (vs ruling 4 A), require `web_ui` `.tgz` +
   partial static (vs ruling 9 A), assert no new describe/TUI fields (vs ruling
   11 A), and state "no product/CLI/TUI/schema change" (vs rulings 6-8/11).
   Those H1 rows must be updated, not silently kept.
2. **Release layer has no executable test/acceptance yet:** rulings 1/3/4/10/12
   define a release tree, per-ecosystem packages, manifest/checksums/SBOM, but
   currently no script/test creates or independently consumes it. Must add
   hermetic layout/fixture tests plus real-tool consumer smoke (and negative
   proofs for missing native assets/checksums).
3. **Product-level changes need product-level tests/diagnostics/schema:** rulings
   6-8 add a cleanup command with TTY/non-TTY/TUI/frozen semantics and new
   diagnostics; ruling 11 adds optional fields to closed
   `schemas/query.schema.json`. Need CLI/PTY/TUI tests, diagnostic/schema
   registry updates, and golden updates under `check.sh --strict`.
4. **Binary/archive leak verification is missing:** current `bindings_prefix_check`
   only scans text suffixes; ruling 5 A requires ELF/Node/DLL/archive scanning,
   strip-check/RUNPATH checks, and negative proofs planting workspace paths.
5. **Gates must be registered explicitly:** new hermetic checks belong in the
   existing strict gate census (`scripts/check.sh --list`, `CONSTRAINTS.md`,
   context budget) or new registered legs; real-tool consumer/release tests run
   in `test-examples-real.sh bindings` / CI integration/system lanes, report
   `BLOCKED` honestly, and never count blocked as PASS. Do not weaken gates or
   add `#[ignore]`.
6. **Acceptance is split across workstreams:** product/CLI/TUI/schema changes
   (rulings 6-8, 11) need a product-level implementation plan/tests; example/
   release changes (rulings 1-5, 9, 10, 12) need example + release tooling
   tests. Both share the same evidence/acceptance record.

### H1 Baseline Supersessions (update these tests/doc claims)

| H1 baseline claim/test | Superseded by | Required follow-up test/doc change |
|---|---|---|
| All prefixes except `cpp_util` contain core header/so/pc/cmake | Ruling 2 C | Only `c_binding`/`cpp_binding` staging prefixes carry core runtime; custom/language/web/rust staging assert absent; release packages carry native per ecosystem |
| `metadata/members.json` copied/listed/validated | Ruling 4 A | Remove copy/source validator requirements; assert `metadata/members.json` absent; CMake-only `sdk-manifest.json` documented/asserted; verify per-target/transitive licenses |
| `web_ui` staging has `.tgz` + partial `static/app.js`/fake package.json | Ruling 9 A | Assert complete static dir (`index.html`/`app.css`/`app.js`) + `server.mjs`, no source tgz, no core/addon in web staging |
| `describe`/TUI only existing fields; "no CLI/TUI/schema change" | Ruling 11 A; rulings 6-8 | Assert optional additive install metadata fields + TUI display; add cleanup command tests/diagnostics/schema updates; existing fields unchanged |
| `clean` build-only / no install-root cleanup command | Rulings 6-8 | Keep `clean` build-only; add dedicated cleanup command tests (legacy-only scope, unknown fail-closed, TTY/TUI confirm, dedicated flag, non-TTY error, frozen refusal) |
| C/C++ SDK packs are include-only / no linkage claim | Ruling 3 B | Fix CMake package names/configs/target linkage/ConfigVersion/SONAME/pkg-config; add real C/C++ consumer smoke from installed prefix |
| Text-suffix-only leak scan; "no absolute path leak" claim | Ruling 5 A | Release/strip builds, `$ORIGIN` RUNPATH; scan ELF/Node/DLL/archives for workspace paths; update evidence wording |
| Flat staging only; hardcoded `linux-x64`/`0.1.0`/debug path literals | Ruling 10 A | Keep staging flat/target ids stable; derive/centralize literals; release path tests `<platform>/<version>/...` |
| H1 smoke only builds staging; no release artifacts | Rulings 1/12 | Add release layout/package/manifest/SBOM checks and per-ecosystem consumer tests; optional monolithic bundle checks if produced |

### Ruling-by-Ruling Coverage Matrix

| Ruling | Acceptance criteria (must pass) | Hermetic automated tests | Real-tool/consumer tests | Proposed negative proofs (red/green) | Gate / evidence ownership |
|---|---|---|---|---|---|
| **1 B** staging + release aggregate tree | Staging remains per-target; release tree exists at `dist/release/bindings/<platform>/<version>/`; staging not treated as publishable; release tree built from validated staging/packages with manifest | Fixture/validator release layout checks; `bindings_example`/release-plan tests; unit tests for release path assembly (no real tools) | Real smoke `run ... release` generates release tree; assert only expected top-level dirs/files; no staging-only fragments in release | N84 remove/omit release tree or required release index -> release acceptance fails; restore green | `workspace-fixtures`, new release hermetic test (registered in `check.sh --list` if new leg), real smoke, evidence |
| **2 C** core runtime only where needed | `cpp_util` core-free; `c_binding`/`cpp_binding` carry core runtime + SDK; `rust_core`/`python_binding`/`csharp_binding`/`node_binding`/`web_ui` staging have no core header/so/pc/cmake; release packages carry native appropriately | Update `bindings_prefix_check`/fixture tree map/self-test; assert explicit absent lists for custom prefixes | Real smoke per-prefix tree checks (absence of core in custom prefixes); release package native checks | N85 remove core from `c_binding` -> staging/SDK tests red; N86 add core runtime to `python_binding` staging -> forbidden-file check red; restore green | `workspace-fixtures`, `bindings_example`, `bindings.json` golden refresh, real smoke, evidence |
| **3 B** C/C++ SDK contract now | Installed C/C++ prefixes are discoverable via `CMAKE_PREFIX_PATH`/`find_package(<correct pkg>)` and `pkg-config`; exported target links core; ConfigVersion present; SONAME/version symlink; pkg-config names/flags consistent; real compile+link+run works; language packages stay staging fragments | Static CMakeLists/pc fixture checks; self-test mutations for wrong config filename/package name/missing link/ConfigVersion/SONAME flags; CLI fixture asserts docs/tree | Real smoke creates external CMake and pkg-config C/C++ consumers against installed prefix, compiles/links/runs; verifies `readelf` SONAME/version symlink; `cpp_util` remains usable | N87 rename/remove CMake config or package-name mismatch -> consumer/fixture red; N88 strip exported target core linkage -> link/consumer red; N89 remove SONAME/ConfigVersion or break pc Name -> checks red; restore green | Cargo/fixture tests; real smoke consumer cells; `workspace-fixtures` self-test; docs `derived/adapters.md`/`cli.md`; evidence |
| **4 A** metadata & licenses | No per-prefix `members.json` copies; `sdk-manifest.json` only in CMake managed prefixes and documented as CMake-only; per-target/transitive licenses accurate; release manifest/checksums/licenses/SBOM generated only after final artifacts | Fixture validates absence/presence, license content per prefix/transitive, release manifest schema/digests; self-test mutations | Real smoke verifies prefix license files and release manifest/SBOM/checksum match final package bytes; regenerate artifact after manifest change fails verification | N90 reintroduce `metadata/members.json` -> fixture/tree red; N91 corrupt/miss license -> license check red; N92 mutate final artifact after manifest/checksum -> release verification red; restore green | `workspace-fixtures`, release hermetic test, real smoke, docs `derived/adapters.md`/example README, evidence |
| **5 A** binary hygiene & leak scan | Installed `.so`/Node addon/DLL stripped/no debug_info; RUNPATH relative `$ORIGIN`/no absolute workspace/build paths; ELF/Node/DLL/archives scanned for workspace path/`.polyorch` leaks; evidence claims truthful | Hermetic scanner unit tests over synthetic ELF/archive fixtures (planted workspace path rejected; clean accepted); static script/rpath/fixture checks; self-test mutations | Real smoke runs `readelf -d`/`file`/`ldd`/archive scan on installed `.so`, Node addon, nupkg DLL, wheels/tgz/crate; no absolute workspace path | N93 install unstripped/absolute-RPATH binary or plant workspace path in archive -> scanner/gate red; restore green | Scanner unit/fixture gate (register if new leg), real smoke, evidence wording fix |
| **6/7/8 C-dedicated cleanup command** | Dedicated top-level cleanup command owns only known R12 legacy entries under `dist/install/bindings`; current 8 prefixes/unknown entries untouched (unknown fails closed with listing); ordinary install detects legacy and fails closed pointing to command; TTY prompt default No listing entries; TUI action/modal default Cancel listing impact; dedicated descriptive long opt-in flag (no generic `-f`/`--force`); non-TTY/`--json`/CI without flag structured error exit non-zero; `--dry-run` delete/keep preview; `--frozen`/`--locked` fail closed; `clean` remains build-only | Product cargo tests: CLI flag parsing/usage/help, legacy detector unit tests (known vs unknown vs current prefix), dry-run JSON/text snapshots, non-TTY/JSON error diagnostic+exit code, frozen/locked refusal, CLI interactive PTY default-No/cancel/yes, TUI modal confirm/cancel/default focus, diagnostic registry/schema update; fixture self-test for legacy signatures | Real smoke plants legacy entries, asserts ordinary install fails closed, runs dry-run, confirms interactive/flag cleanup removes only legacy entries and preserves current prefixes/unknown files; TUI PTY/exec tests; update example/docs cleanup migration | N94 unknown/foreign entry present -> cleanup refuses and deletes nothing; N95 TTY prompt default/cancel -> no deletion; N96 non-TTY/JSON no flag -> diagnostic/exit 2, no deletion; N97 TUI cancel/default -> no deletion; N98 `--frozen`/`--locked` cleanup -> refusal; N99 dedicated flag skips prompt and deletes only legacy; restore green | Product CLI/TUI/diagnostic/schema tests + `check.sh` docs/diagnostics gates; `test-examples-real.sh bindings` cleanup cells; docs `derived/cli.md`/example README; evidence |
| **9 A** Web staging layout | `web_ui` staging contains `index.html`, `app.css`, `app.js` complete static output + `server.mjs`, no source-only `.tgz`, no core/addon; static server/test works from built output; API server documented dependency on separately installed node binding/env | `web` build tests/static file manifest checks; fixture/prefix tree validation; golden/fixture updates | Real smoke serves installed static dir, verifies `/` HTML, CSS, JS 200; bounded server smoke starts with documented node binding env or honest BLOCKED; no source tgz assertion | N100 remove `index.html`/`app.css`/`app.js`/`server.mjs` or reintroduce source tgz/core into web staging -> prefix/web checks red; restore green | `workspace-fixtures`, web test crate/script, real smoke, docs `examples/bindings/README.md`/tutorials; evidence |
| **10 A** flat staging + release namespace/naming | Staging flat `dist/install/bindings/<target>/` and target ids stable; hardcoded platform/version/profile/source path literals removed/centralized; release tree uses `<platform>/<version>`/canonical public names; docs state one active staging platform/version; source/target naming mappings documented | Fixture/CLI asserts target ids/staging paths unchanged; static lint/self-test rejects hardcoded `linux-x64`/`0.1.0`/debug path in installer (or checks centralized source); release path test across platform/version fixtures; lock regenerated | Real smoke confirms staging paths/existing commands unchanged; release tree path contains platform/version; derive values work; real consumer release checks | N101 add platform/version segment to staging or rename target id -> fixture/CLI red; N102 reintroduce hardcoded platform/version/debug path literal -> static check red; restore green | `workspace-fixtures` self-test, `bindings_example`, release hermetic test, real smoke, lock freshness, docs |
| **11 A** describe/TUI install metadata | `describe` action rows gain optional additive install metadata (prefix, managed/custom mode, destructive/replacement risk; exact schema names documented); existing fields/types/semantics unchanged; TUI Details/action summary show same info before Install; no new TUI action or install behavior change; schema/golden/docs updated; strict consumers told to refresh schema | `crates/polyorch-config`/CLI schema tests; `schemas/query.schema.json` additive validation + golden/fixture refresh; `bindings_example` asserts fields for managed vs custom targets and existing fields unchanged; TUI unit/fullscreen tests assert Details lines and action bar unchanged; plan/run JSON snapshot | Real smoke `describe --json` checks all 8 targets expose prefix/mode/risk correctly; TUI PTY test renders fields before Install; no behavior change on actual install | N103 remove metadata field/make it required/rename existing field -> schema/CLI test red; N104 TUI Details omit install metadata -> TUI test red; restore green | `schema-golden`, `diagnostics` (if any), cargo CLI/TUI tests, `bindings_example`, `tui_exec`/`tui_fullscreen`, `doc-examples`, real smoke, docs `derived/cli.md`; evidence |
| **12 A** per-ecosystem release packages + metadata | Release contains self-contained publishable packages: Python platform wheel (core bundled, `$ORIGIN` RPATH) + sdist; C# nupkg `runtimes/linux-x64/native/`; Node package with addon/native; buildable Rust crate; complete Web static+server/adapter; working C/C++ SDK; release manifest/checksums/licenses/SBOM match final artifacts; optional monolithic archive if produced | Hermetic archive-content tests (wheel tags/contents, nupkg runtimes path, Node tgz addon/native, crate contents, web files, manifest schema/digest format); fixture/self-test mutations for missing native/manifest; checksum verifier unit test | Real smoke inspects packages with unzip/tar/readelf and runs consumers from installed/extracted outputs: Python wheel import/load core; C# nupkg unpack/RID asset check (dotnet run if available else honest BLOCKED); Node extracted require/addon; Rust extracted crate build/check (or documented env contract); Web static 200 + bounded server API health/score; C/C++ consumer smoke; verify checksum/SBOM/licenses match bytes; optional bundle contents if generated | N105 remove core `.so` from Python wheel or wrong wheel tag -> package/consumer red; N106 remove NuGet `runtimes/linux-x64/native/` asset -> archive/consumer red; N107 remove Node addon/native -> archive/consumer red; N108 break Web static/server bundle -> serve smoke red; N109 corrupt manifest/checksum/license or break Rust crate build -> release verification red; restore green | `workspace-fixtures`/release hermetic test registered in gate census, `test-examples-real.sh bindings` release/consumer cells or new registered real smoke selector, CI integration/system lane, docs/README/evidence |

### Gate and Evidence Requirements

- **Strict gates (`bash scripts/check.sh --strict`):** must stay green
  (currently 38 legs) and cover all hermetic checks. Existing legs to extend:
  `workspace-fixtures` (+ `--self-test`), `schema-golden` (query schema/fixtures
  for ruling 11), `diagnostics` (new cleanup diagnostics for rulings 6-8),
  `doc-examples`, `doc-links`, `gate-i18n`, `context-budget`, `doc-recon`,
  `tests-layout`, `quarantine`, `licenses`. Any new standalone hermetic check
  script must be registered in `scripts/check.sh --list` / `CONSTRAINTS.md` /
  context budget inventory (no unregistered side gate); no gate weakening or
  new `#[ignore]`.
- **Cargo/CLI/TUI tests:** `cargo test --workspace --locked` (all existing +
  new unit/integration/TUI PTY tests), `bindings_example`,
  `example_log_matrix` + refreshed `bindings.json`, `tui_exec`/`tui_fullscreen`;
  fmt/clippy clean.
- **Real-tool acceptance:** extend `scripts/ci/test-examples-real.sh bindings`
  (or add a registered selector) for real SDK consumers, staging tree checks,
  cleanup command cells, web static/server smoke, release package/consumer/
  manifest checks. Missing tools/network must report `BLOCKED` (never PASS);
  run in local verification and CI integration/system lanes; real-browser smoke
  remains evidence/manual unless a Playwright dependency is separately approved.
- **Evidence:** append to `docs/governance/bindings-example-evidence.md`:
  exact commands/results, proposed N84-N109 negative proofs red/green, honest
  limits (platform Linux x64, locked/frozen adapter caveats, blocked consumer
  rows). Update `examples/bindings/README.md`, `examples/README.md`,
  `docs/tutorials.md`, `docs/derived/adapters.md`, `docs/derived/cli.md`,
  plan index/status and context-budget inventory as each workstream lands.
- **Lock/reproducibility:** any config/script/CMake/packaging change that enters
  lock inputs must be followed by tooling regeneration of
  `examples/bindings/polyorch.lock` (never hand-edit); locked/frozen tests must
  cover changed actions/scripts.
- **Acceptance sign-off:** follow-up work is accepted only when (a) every ruling
  matrix row's hermetic tests and gate checks pass, (b) real-tool consumer/
  release acceptance passes or records honest BLOCKED rows separately, (c)
  N84-N109 (or documented successors) are observed red then green and recorded,
  (d) docs/evidence/plan status updated, (e) no commit/push/release/remote CI
  claim is implied.

## Follow-Up Implementation Tasks (Rulings 1-12; authorized 2026-12-29)

> **Status: implemented and verified locally 2026-12-29** (user authorized
> after adjudication and review). Evidence appended to
> `docs/governance/bindings-example-evidence.md`; optional monolithic release
> archive intentionally not generated (optional). No commit/push/release/remote
> CI claim.

### Slice F1: Staging alignment and hygiene (rulings 2C, 4A, 5A, 9A, 10A)

- [x] Update `examples/bindings/packaging/install_member.js`: remove core
      runtime/members.json copies from custom prefixes; keep only member
      artifacts + correct licenses; derive platform/version/profile paths
      (no hardcoded `linux-x64`/`0.1.0`/debug literals); complete web staging
      (static index.html/app.css/app.js + server.mjs, no source tgz);
      update `packaging/` metadata/files and CMake install rules for
      `sdk-manifest.json`/license accuracy (remove `metadata/members.json`).
- [x] Update C/C++/cpp-util CMake install rules: per-target licenses,
      CMake configs/version files, SONAME/versioned core lib copy,
      pkg-config names/Libs/Requires, imported core target linkage;
      `cpp_util` CMake ConfigVersion; keep SDK completeness validation green.
- [x] Update `web/scripts/build-web.mjs`, `web/server.mjs` env/static
      resolution, node build RPATH `$ORIGIN`, Rust build profile/strip/RPATH
      and build.rs dependency override for release crate.
- [x] Update fixture validator/self-test, `bindings_example`, matrix fakes +
      golden, real smoke tree/prefix checks, README/tutorials/adapters docs for
      new staging trees/licenses/metadata/web layout; regenerate lock via
      tooling after script/CMake finalization.

### Slice F2: Product cleanup command and describe/TUI metadata (rulings 6-8, 11)

- [x] Implement dedicated top-level cleanup CLI command (legacy-only scope,
      unknown fail-closed, dry-run delete/keep preview, dedicated long opt-in
      flag, TTY prompt default No, non-TTY/JSON/CI structured error, frozen/
      locked refusal) + TUI action/modal default Cancel; keep `clean` build-only.
- [x] Add cleanup diagnostics to registry/docs with CLI/PTY/TUI/negative tests.
- [x] Extend `describe` action rows with optional additive install metadata
      (`prefix`, install mode managed/custom, destructive-reset/risk) and render
      in TUI Details/action summary before Install; update query schema/goldens,
      CLI tests, TUI tests, docs; existing fields unchanged.

### Slice F3: C/C++ SDK consumer acceptance (ruling 3B)

- [x] Real smoke external CMake (`find_package` discoverability + link/run) and
      pkg-config compile/link/run consumers for C/C++ prefixes and `cpp_util`;
      verify SONAME/versioned file/config version/pkg-config naming; negative
      proofs for missing/mismatched config/linkage/SONAME.

### Slice F4: Release aggregate layer and per-ecosystem packages (rulings 1B, 12A)

- [x] Add release builder script/tool (example-local, no new dependencies)
      producing `dist/release/bindings/<platform>/<version>/` per-ecosystem
      self-contained packages: Python platform wheel (bundled core + `$ORIGIN`
      RPATH + fixed loader) + sdist; C# nupkg with `runtimes/linux-x64/native/`;
      Node package with addon/native + loader fallback; buildable Rust crate;
      complete Web static+server/adapter; working C/C++ SDK prefix; release
      manifest/checksums/licenses/SBOM generated after final artifacts; optional
      monolithic archive.
- [x] Update loaders/build scripts for installed package resolution
      (Python `_native.py`, C# `PolyglotCore.cs`, Node `src/index.mjs`/build
      script, Web server env/static, Rust build.rs env override) while keeping
      workspace behavior.
- [x] Add hermetic release layout/archive/manifest tests + real consumer smoke
      (wheel install/import, nupkg archive/native asset, Node extracted
      require/addon, Rust crate build/check, Web static/API server, C/C++
      consumer, checksum/SBOM verification) and negative proofs N84-N109;
      update docs/evidence.

### Slice F5: Gates, negative proofs, evidence, closeout

- [x] Run `cargo test --workspace --locked`, `bindings_example`,
      `example_log_matrix`, fmt/clippy, fixtures self-test, real bindings smoke,
      `bash scripts/check.sh --strict`; observe N84-N109 red/green and record in
      `docs/governance/bindings-example-evidence.md`.
- [x] Update plan checklist/status, READMEs/docs/context budget/plan index;
      honest BLOCKED limits; no push/commit/release claim.

## Open Items / Risks

- **Rulings applied:** R1-R10 were adjudicated 2026-12-28; R11 was implemented
  then superseded by R12 (task-based selective build/install composition) on
  2026-12-29; R12 was superseded by R13/H1 (revised after expert-panel review,
  implemented locally 2026-12-29); current implemented state is R1-R10 + R12 +
  R13/H1. R1 remains the only approved core behavior change.
- **Platform scope:** Linux x64 only for v1 example paths (`.so`, Pixi
  `linux-64`); loaders are centralized so future platforms can extend them.
- **Tool/network availability:** real toolchain or network blocks during
  verification must be reported honestly; no blocked cell counts as PASS.
- **C# test semantics (R8):** offline .NET example has no external test
  framework package; `run` executes its self-check assertion, while `test`
  follows the dotnet adapter's standard command behavior (build/verb coverage
  only). Verify/record actual output on the host; adding a NuGet test framework
  or custom test action requires a new ruling; fresh-copy C# `--locked` is
  excluded unless restore state is prepared.
- **Browser automation boundary:** default coverage is automated API/static/UI
  bundle controller tests plus a real-browser smoke recorded during
  verification; automated real-browser execution in CI requires a separately
  approved Playwright/browser dependency and is not claimed by the zero-dep
  default.
- **Fast vs real proof:** `cargo test`/matrix hermetic checks use fake tools and
  prove orchestration/graph/contracts; only the real-tool smoke proves native
  compilation/linking/binding behavior, and its blocked rows must remain
  distinct from PASS.
- **Long-running server:** `run target:web_ui` intentionally stays in the
  foreground until interrupted; automated tests use an in-process helper and
  ephemeral port instead of pretending `run` terminates.
- **H1 follow-up (implemented locally 2026-12-29; revised after expert-panel
  review):** per-target install actions and thin combination tasks are
  implemented per the Follow-Up Plan H1 section above and verified locally
  (8 targets with enabled install actions, 4 thin group tasks, exact per-target
  prefixes/trees, custom guards, N74-N83, 119 PASS smoke cells; evidence in
  `docs/governance/bindings-example-evidence.md`). The implementation uses
  `POLYORCH_INSTALL_PREFIX`, binding `args`, per-target outputs/exact-slot/
  symlink guards, existing-only TUI/describe fields, exact per-target trees,
  and lock regeneration after P2.
- **Historical R12 task install scope (superseded by H1 planned):** base tasks
  install an artifact tree at fixed `dist/install/bindings/`; individual
  language adapters still lack managed install, and Python/Node/C#/Web loaders
  do not yet automatically resolve the installed core `lib/` or ship standalone
  ecosystem packages. Task installs also had no managed ledger/prefix
  override/whole-tree rollback. H1 replaces this with per-target install actions
  while keeping custom installs outside the managed ledger.
- **Generated artifacts:** `.polyorch/`, `dist/`, `.node` binaries, node
  `node_modules`, Python bytecode/venv/build artifacts remain ignored; only
  source, manifests, locks, docs, and tests are tracked.
