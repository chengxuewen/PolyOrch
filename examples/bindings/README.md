# Rust-Core Bindings and Web UI Example Workspace

Public example workspace `bindings-example` demonstrating a Rust core crate that
depends on a C++ utility library, exports a stable C ABI, and is consumed by C,
C++, Python, C#, and JavaScript/TypeScript (Node) bindings plus a browser web UI
through the TS/JS Node binding.

## Prerequisites

- Linux x64 product scope for this example.
- Default environment `dev` uses the committed `pixi.toml`/`pixi.lock` binding
  (`provider = "pixi"`), provisioning CMake/Ninja, C/C++ compilers, Cargo/Rust,
  Python/uv, Node.js/pnpm, and the .NET 8 SDK. Materialize it with
  `polyorch --manifest examples/bindings/polyorch.toml env install` on first use.
- Native manifests and lockfiles stay authoritative: `pixi.lock`,
  `polyorch.lock`, `rust-core/Cargo.lock`, `bindings/python/uv.lock`,
  `bindings/node/pnpm-lock.yaml`, `bindings/csharp/packages.lock.json`, and
  `web/pnpm-lock.yaml`. Generate/verify locks with their tools; never hand-edit.
- Run commands from the repository root with `polyorch` (or
  `./polyorch.sh cli --manifest examples/bindings/polyorch.toml ...`).

## Directory Structure

```text
examples/bindings/
├── README.md
├── LICENSE
├── polyorch.toml / polyorch.lock
├── pixi.toml / pixi.lock
├── cpp-util/                              # C++ utility library (CMake)
│   ├── CMakeLists.txt
│   ├── CMakePresets.json
│   ├── LICENSE
│   ├── cpp_util.pc
│   ├── include/cpp_util/{cpp_util.hpp,cpp_util_c.h}
│   └── src/{cpp_util.cpp,cpp_util_c.cpp,cpp_util_demo.cpp}
├── rust-core/                             # Rust core crate (Cargo)
│   ├── Cargo.toml / Cargo.lock
│   ├── build.rs
│   ├── LICENSE
│   ├── include/polyglot_core.h            # C ABI header
│   ├── src/lib.rs                         # cdylib/staticlib/rlib + C exports
│   └── src/main.rs                        # CLI parity demo
├── bindings/
│   ├── c/                                 # C header usage (CMake)
│   ├── cpp/                               # C++ thin wrapper + usage (CMake)
│   ├── python/                            # ctypes binding + pytest/CLI example
│   ├── csharp/                            # .NET 8 P/Invoke binding + self-check
│   └── node/                              # Node-API addon + JS/TS examples
├── packaging/                             # Static metadata, install actions, release builder
│   ├── polyglot_core.pc
│   ├── polyglot_bindingsConfig.cmake
│   ├── install_member.js
│   ├── elf_rpath.py
│   └── build_release.py
└── web/                                   # Browser TS/JS web UI + Node HTTP bridge
    ├── package.json / pnpm-lock.yaml
    ├── server.mjs
    ├── scripts/build-web.mjs
    ├── src/app.ts
    ├── public/{index.html,app.css}
    └── test/{web.test.mjs,ui.test.mjs}
```

## Architecture

Build-time dependency graph:

```text
cpp_util [cmake]
    │  target:cpp_util#pack writes .polyorch/build/cpp_util/release/install/
    │  headers + libcpp_util.a + CMake package config + .pc + license
    ▼
rust_core [cargo]
    │  build.rs links cpp_util SDK + libstdc++; exports libpolyglot_core.so
    │  and rust-core/include/polyglot_core.h; CLI binary for parity
    │
    ├── c_binding      [cmake]  needs target:rust_core#build
    ├── cpp_binding    [cmake]  needs target:rust_core#build
    ├── python_binding [python] needs target:rust_core#build
    ├── csharp_binding [dotnet] needs target:rust_core#build
    ├── node_binding   [node]   needs target:rust_core#build
    └── web_ui         [node]   needs target:node_binding#build

Install actions and thin combination tasks (examples/bindings/polyorch.toml):
  target:<id>#install  cpp_util/c_binding/cpp_binding: native managed CMake install
                      rust_core/python/csharp/node/web: custom JS action (non-managed)
  tasks.install_native / install_native_web / install_python_csharp / install_all
                      kind = "group", needs only target:<id>#install
```

Runtime binding paths:

```text
C example / C++ wrapper ───────────────┐
Python ctypes wrapper ─────────────────┤
C# P/Invoke + native resolver ─────────┼──► libpolyglot_core.so ──► libcpp_util.a
Node-API addon (JS + TS examples) ─────┘       C ABI exports         C++ helpers
Browser TS/JS UI ──HTTP──► web/server.mjs ──► node binding ──► Rust core
```

`clean` is an independent inverse action: the planner does not attach target
build `needs` to `clean` nodes, so cleaning any target does not rebuild its
dependencies; explicit clean action prerequisites remain rejected.

## Targets

| Target | Adapter | Needs | Entry point / example |
|---|---|---|---|
| `cpp_util` | `cmake` | — | C++ utility library SDK and `cpp_util_demo` executable/CTest |
| `rust_core` | `cargo` | `target:cpp_util#pack` | Rust core library, C ABI, `polyglot_core_demo` CLI, unit tests |
| `c_binding` | `cmake` | `target:rust_core#build` | `bindings/c/example.c` links against `libpolyglot_core.so` |
| `cpp_binding` | `cmake` | `target:rust_core#build` | `bindings/cpp/example.cpp` uses `polyglot_core.hpp` wrapper |
| `python_binding` | `python` | `target:rust_core#build` | `polyglot_core` ctypes package, pytest, CLI script |
| `csharp_binding` | `dotnet` | `target:rust_core#build` | `PolyglotCore` P/Invoke binding and self-checking `Program.cs` |
| `node_binding` | `node` | `target:rust_core#build` | Node-API addon, JS and TS examples, `types/index.d.ts` |
| `web_ui` | `node` | `target:node_binding#build` | Browser TS/JS UI and local Node HTTP bridge |

## Shared C ABI

- `uint32_t polyglot_core_abi_version(void)` returns `1`.
- `uint32_t polyglot_core_score(const char *label, int32_t raw)` hashes the
  NUL-terminated UTF-8 label with the C++ utility and adds `raw` clamped to
  `0..100`. `NULL` label is treated as the empty label. No caller-owned memory
  is allocated.
- Canonical default result used by examples and tests:
  `polyglot_core: abi=1 score=2966450979` for `("polyglot", 150)`.

## Build, Test, Run

```bash
polyorch --manifest examples/bindings/polyorch.toml env install
polyorch --manifest examples/bindings/polyorch.toml build target:rust_core
polyorch --manifest examples/bindings/polyorch.toml test target:rust_core
polyorch --manifest examples/bindings/polyorch.toml run target:rust_core
polyorch --manifest examples/bindings/polyorch.toml build target:c_binding
polyorch --manifest examples/bindings/polyorch.toml test target:c_binding
polyorch --manifest examples/bindings/polyorch.toml run target:c_binding
polyorch --manifest examples/bindings/polyorch.toml build target:cpp_binding
polyorch --manifest examples/bindings/polyorch.toml test target:cpp_binding
polyorch --manifest examples/bindings/polyorch.toml run target:cpp_binding
polyorch --manifest examples/bindings/polyorch.toml build target:python_binding
polyorch --manifest examples/bindings/polyorch.toml test target:python_binding
polyorch --manifest examples/bindings/polyorch.toml run target:python_binding
polyorch --manifest examples/bindings/polyorch.toml build target:csharp_binding
polyorch --manifest examples/bindings/polyorch.toml run target:csharp_binding
polyorch --manifest examples/bindings/polyorch.toml build target:node_binding
polyorch --manifest examples/bindings/polyorch.toml test target:node_binding
polyorch --manifest examples/bindings/polyorch.toml run target:node_binding
polyorch --manifest examples/bindings/polyorch.toml build target:web_ui
polyorch --manifest examples/bindings/polyorch.toml test target:web_ui
```

Each target also supports its adapter-enabled `pack`/`clean` actions. C/C++
binding packs install headers, discoverable CMake configs/ConfigVersion files,
exported targets linked to the shared core library, pkg-config metadata
(`polyglot_c`/`polyglot_cpp` requiring `polyglot_core`), licenses, and the
versioned core runtime (`libpolyglot_core.so` + `.so.1` with SONAME/`$ORIGIN`
RUNPATH). Build/test/pack/run/clean are target actions only; there are no
`build_*`/`pack_*` wrapper tasks.

### Install Actions and Combination Tasks

Every target exposes an enabled `install` action:

| Target | Install implementation | Configured prefix | Same-target prerequisites |
|---|---|---|---|
| `cpp_util` | native CMake managed install | `dist/install/bindings/cpp_util` | adapter `pack` |
| `c_binding` | native CMake managed install | `dist/install/bindings/c_binding` | adapter `pack` |
| `cpp_binding` | native CMake managed install | `dist/install/bindings/cpp_binding` | adapter `pack` |
| `rust_core` | custom JS action (`packaging/install_member.js`) | `dist/install/bindings/rust_core` | `build`, `pack` |
| `python_binding` | custom JS action | `dist/install/bindings/python_binding` | `pack` |
| `csharp_binding` | custom JS action | `dist/install/bindings/csharp_binding` | `pack` |
| `node_binding` | custom JS action | `dist/install/bindings/node_binding` | `build`, `pack` |
| `web_ui` | custom JS action | `dist/install/bindings/web_ui` | `build`, `pack` |

```bash
# install one target (its needs/prerequisites build what it needs)
polyorch --manifest examples/bindings/polyorch.toml install target:python_binding
polyorch --manifest examples/bindings/polyorch.toml install target:cpp_util --replace

# named combination aliases (thin group tasks; only target install needs)
polyorch --manifest examples/bindings/polyorch.toml run task:install_native
polyorch --manifest examples/bindings/polyorch.toml run task:install_native_web
polyorch --manifest examples/bindings/polyorch.toml run task:install_python_csharp
polyorch --manifest examples/bindings/polyorch.toml run task:install_all
```

| Task | `kind` | `needs` (only these) | Meaning |
|---|---|---|---|
| `install_native` | `group` | `cpp_util`, `c_binding`, `cpp_binding` `#install` | C/C++ CMake SDK targets only (excludes `rust_core`) |
| `install_native_web` | `group` | native + `node_binding`, `web_ui` `#install` | native + Node/Web |
| `install_python_csharp` | `group` | `python_binding`, `csharp_binding` `#install` | Python + C# |
| `install_all` | `group` | all eight `target:<id>#install` | every target prefix |

The 44 task-based/R12 helpers (`build_*`, `pack_*`, copy/exec/reset tasks) were
removed; tasks are only these four combination aliases. In the TUI, each target
shows `Install i` in its action bar/contextual palette; Details/`describe` expose
read-only install metadata (`prefix`, `installMode: managed|custom`,
`destructiveReset`) and TUI Details show the same prefix/mode/reset summary.
Tasks tree entries only run via `task.run` (`r`).

Each target installs a staging prefix under `dist/install/bindings/<target>/`.
Only the C/C++ SDK prefixes carry the core runtime; language/web/rust staging
prefixes are lean member staging (no core `.so`, no `metadata/members.json`):
CMake prefixes also carry their `sdk-manifest.json`; all prefixes carry
`share/licenses/LICENSE` plus the applicable component license(s):

```text
dist/install/bindings/
├── cpp_util/       # C++ SDK + cpp_utilConfigVersion + licenses + sdk-manifest (no core runtime)
├── c_binding/      # core runtime (include/so/.so.1/pc/CMake config+version) + C SDK + licenses + sdk-manifest
├── cpp_binding/    # core runtime + C++ SDK + licenses + sdk-manifest
├── rust_core/      # bindings/rust/polyglot_core-0.1.0.crate + licenses
├── python_binding/ # bindings/python/*.whl + *.tar.gz + licenses
├── csharp_binding/ # bindings/csharp/PolyglotCSharp.0.1.0.nupkg + licenses
├── node_binding/   # bindings/node/polyglot_core.node + polyglot-node-binding-0.1.0.tgz + licenses
└── web_ui/         # bindings/web/static/{index.html,app.css,app.js,package.json} + server.mjs + licenses
```

Install semantics and limits:

- **CMake targets** (`cpp_util`, `c_binding`, `cpp_binding`) use the D99 managed
  install lifecycle per target prefix: ledger/journal ownership, transactional
  replacement of owned prefixes, modified/foreign prefix fail-closed with
  `POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED`, `--replace` override, and TUI
  confirmation. Single-target `--prefix` override remains existing product
  behavior.
- **Custom JS targets** (`rust_core`, `python_binding`, `csharp_binding`,
  `node_binding`, `web_ui`) are outside the managed ledger: no ledger, whole-tree
  rollback, `--replace`, or foreign-prefix confirmation. The script reads member
  selection from binding `args` and prefix from `POLYORCH_INSTALL_PREFIX`,
  requires the prefix to equal the exact configured target slot (rejecting shared
  root, sibling slots, outside/traversal paths), rejects symlinked prefix
  components, and verifies all required source files before resetting the leaf.
  Validation failure leaves the previous leaf intact; a copy failure after reset
  can leave the target leaf partial/empty. Existing files inside the configured
  target leaf are deleted without confirmation, and repeated install resets and
  retries idempotently.
- **Combination tasks** use configured per-target prefixes. Passing a global
  `--prefix` to a combination task is unsupported: custom actions fail closed
  because it does not equal their target slot (do not use it to graft one managed
  prefix onto all targets).
- **`web_ui`** installs the complete static frontend (`index.html`, `app.css`,
  `app.js`, minimal manifest) plus `server.mjs`; no source-only `.tgz` and no
  Node addon/core copy in web staging. The Node addon/tgz installs via
  `node_binding#install`; run the staging server with `POLYGLOT_NODE_ENTRY` set
  to the workspace Node binding or use the assembled release web package.
- **Staging boundary:** staging prefixes are inspectable stage trees, not final
  ecosystem installers. C/C++ SDK prefixes are consumable via standard CMake
  `find_package(polyglot_c_binding|polyglot_cpp_binding|polyglot_bindings|cpp_util)`
  and pkg-config (`polyglot_c`/`polyglot_cpp` require `polyglot_core`); set
  `LD_LIBRARY_PATH` to the prefix `lib/` (or configure consumer RPATH). Python/
  C#/Node/Rust/Web native packaging lives in the release layer below.
- **Binary hygiene:** installed core/addon binaries are stripped, patched to
  relative `$ORIGIN` RUNPATH, and validated for workspace-path leaks; C# uses
  deterministic no-debug build. `packaging/elf_rpath.py` rewrites conda/compiler
  injected RPATH strings in place without requiring patchelf.

### Stale staging cleanup (explicit dedicated command)

```bash
# preview legacy R12 entries (delete/keep sets); no mutation
polyorch --manifest examples/bindings/polyorch.toml clean-staging-root --dry-run --json
# interactive TTY confirmation ([y/N], default No) or explicit non-interactive opt-in
polyorch --manifest examples/bindings/polyorch.toml clean-staging-root --clear-stale-dist --json
```

The dedicated `clean-staging-root` command removes only known legacy entries
(`bindings/`, `cpp-util/`, root `include/`, `lib/`, `share/`, `metadata/`) under
`dist/install/bindings/`; current target prefixes and unknown/foreign entries are
preserved and unknown entries fail closed. Non-TTY/`--json`/CI without
`--clear-stale-dist` fail closed with `POLYORCH_USAGE_STAGING_CLEAN_CONFIRMATION_REQUIRED`;
`--locked`/`--frozen` refuse cleanup. TUI Action Palette exposes
`Clean stale staging root` (`S`) with a confirmation modal where Enter/N/Esc
cancels (safe default) and y/Y confirms. Ordinary target install fails closed if
legacy entries are detected. Existing `clean` remains build-tree-only.

### Release aggregate layer and per-ecosystem packages

```bash
# after `run task:install_all`, build + verify dist/release/bindings/<platform>/<version>/
python3 examples/bindings/packaging/build_release.py --workspace examples/bindings
python3 examples/bindings/packaging/build_release.py --verify examples/bindings/dist/release/bindings/linux-x64/0.1.0
```

Release artifacts are per-ecosystem self-contained packages (stdlib-only
`build_release.py`, no new deps): Python platform wheel (`py3-none-linux_x86_64`
with bundled `.libs/libpolyglot_core.so` and updated RECORD) + sdist; C# `.nupkg`
with `runtimes/linux-x64/native/libpolyglot_core.so`; Node tgz with
`package/prebuilds/linux-x64/{polyglot_core.node,libpolyglot_core.so.1}`; Rust
crate built against the released `cpp_util` SDK via `POLYORCH_CPP_UTIL_SDK=.../cpp_util`;
Web static+`server.mjs`+bundled Node bridge; consumable C/C++ SDK prefixes;
`manifest.json`, `checksums.sha256`, `sbom.cdx.json`, and bundled licenses
generated/verified after final packaging. A monolithic convenience archive is
intentionally optional and not required.

- `packaging/install_member.js`, `packaging/elf_rpath.py`,
  `packaging/build_release.py`, and static metadata enter lock input digests;
  regenerate `polyorch.lock` through PolyOrch tooling after config/script/CMake
  changes. `install target:rust_core --locked`/`--frozen` is verified in real
  smoke (custom action writes only declared outputs); other targets depend on
  their adapter's locked/frozen command support.

### Web UI run

`polyorch --manifest examples/bindings/polyorch.toml run target:web_ui` starts
the long-running local server (default `127.0.0.1:4173`, `HOST`/`PORT`
overrides, optional `POLYGLOT_WEB_ADDRESS_FILE` JSON discovery file with
`{host, port, pid}`). Open `http://127.0.0.1:4173/`, submit the form, and stop
with Ctrl-C. The browser never loads the Node-API addon directly: `web/server.mjs`
imports the Node binding and exposes `/api/health` and `/api/score`.

## Verification and Limits

- Real-tool smoke: `bash scripts/ci/test-examples-real.sh bindings`
  (`--self-test` included). Missing tools/network are reported `BLOCKED`, never
  counted as `PASS`; inspect the output and evidence record.
- Hermetic coverage: `cargo test -p polyorch-cli --locked --test bindings_example`
  and `example_log_matrix` golden coverage; cleanup command tests in
  `crates/polyorch-cli/tests/staging_cleanup.rs`; release builder self-test via
  `packaging/build_release.py --self-test`; static validation via
  `python3 scripts/ci/validate-workspace-fixtures.py`.
- Real smoke additionally runs external CMake/pkg-config SDK consumers, installed
  web staging server smoke, release builder/verify + extracted Python/Node/Rust/
  C#/Web consumer checks, and cleanup fail-closed/clean cells.
- Linux x64 only (`.so` lookup, Pixi `linux-64`). Binding loaders honor
  `POLYGLOT_CORE_LIB` (and `POLYGLOT_NODE_ADDON`/`NODE_INCLUDE_DIR`) overrides.
- C# has no external NuGet test framework package in this offline example:
  behavioral assertions run through `polyorch run target:csharp_binding`;
  `dotnet test` is the standard adapter verb/build coverage only.
- Browser UI automation covers server/API and compiled-bundle controller tests;
  real-browser Playwright MCP/manual smoke is recorded as evidence, not a CI
  gate (a Playwright browser dependency would need separate approval).
- Node uses Node 26 erasable TypeScript stripping for the TS example and web
  build (`module.stripTypeScriptTypes` is experimental in Node 26; pinned by
  `pixi.lock`).
