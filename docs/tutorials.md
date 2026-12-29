# PolyOrch Tutorials

> **Workflow guide — Phases 0a-2b passed locally on branch `next`; Phase 2c local
> prerequisite/ELF and IDE scope landed with platform CI runners deferred; T3-0 metrics
> basis landed.** These tutorials describe the v1 workflows and contracts from D56-D65
> plus D78 public examples, repo-root dogfood configuration, and the executable thin TUI.
> The Rust CLI/config/graph/lock/fs/QuickJS/adapter/provider/CLI stack is implemented on
> branch `next`; public v0.1.0 tag/release and GitHub-hosted CI are not claimed. The old
> CMake helper surface lives on the old line (maintenance-only, D61/R1). The v1 TOML
> examples below validate against schema v1 via `scripts/ci/check-doc-examples.py`.

## Who This Is For

Contributors/early adopters who want to understand how the replacement `polyorch` CLI is
intended to be configured, invoked, and verified on Linux x64 + Pixi. Exact behavior is
normative in [`./plans/next-gen-orchestrator/DESIGN.md`](./plans/next-gen-orchestrator/DESIGN.md)
and [`./plans/next-gen-orchestrator/PLAN.md`](./plans/next-gen-orchestrator/PLAN.md).

## 1. Model in One Minute

- Native tools keep authority: CMake/Cargo/... build, link, package, resolve internal
  dependencies/native locks.
- `polyorch.toml` holds static orchestration/connection facts only: targets mapped to
  native manifests, primary adapter + typed native selectors, single-provider
  `env`/`exec`/optional `deps` bindings, typed `needs`, `platforms` or `platform_set`,
  tasks and optional `[plugins.<id>]`.
- Cross-target edges are explicit typed `needs` (`target:`, `target:<id>#<verb>`,
  `task:`, `artifact:<target>/<artifact-id>`); artifacts hand off via canonical refs +
  explicit consumer binding; no implicit manifest inference or TOML condition language.
- Built-in deterministic tasks are `copy` and filesystem `link` plus `group` gates;
  packaging formats stay with native tools/adapters. Copy/link/host fs writes use
  fd-relative confinement and write only declared outputs.
- Orchestration scripts are JS/ES modules (`runtime = "js"`) executed by embedded official
  QuickJS `2026-06-04` in an isolated runner with limits/deterministic profile; no
  external Python/Node/Lua orchestration runtime.
- One Rust operation registry exposes `copy`/`link` as TOML tasks, leaf CLI commands
  (`polyorch fs copy`/`fs link`), and JS host bindings (`polyorch.fs.*` + `.d.ts`).

## 2. Prerequisites and Minimal Workspace (Target Contract)

Fresh Linux x64 machine prerequisites: a PolyOrch release binary pinned by
`.polyorch-version`/wrapper (release archives bundle the pinned `pixi` executable beside
`polyorch`; development trees may have `pixi` on PATH). Project environments declared in
`polyorch.toml` provision CMake/Ninja, C/C++ compilers, Cargo/Rust, Python/uv,
Node/pnpm, and .NET on demand from committed `pixi.toml`/`pixi.lock` into pixi's shared
cache and `.pixi/envs` during default/`--locked` execution; `plan`/`--dry-run`/`--frozen`
are read-only and `polyorch env install` prewarms. `polyorch doctor` checks versions and
prints fix hints.

```text
acme/
├── polyorch.toml
├── pixi.toml / pixi.lock
├── native/CMakePresets.json          # native CMake project (authoritative)
├── crates/host/Cargo.toml            # native cargo project (authoritative)
├── tools/gen_bindings.js             # embedded QuickJS task script
└── idl/
```

```toml
[workspace]
name = "acme"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"
platform_set = "linux"

[platform_sets.linux]
platforms = ["linux-x64"]

[targets.cpp_core]
adapter = "cmake"
manifest = "native/CMakePresets.json"
preset = "release"

[targets.host]
adapter = "cargo"
manifest = "crates/host/Cargo.toml"
package = "host"
profile = "release"
needs = ["target:cpp_core"]

[env.dev]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[exec.host]
provider = "host"

[tasks.gen_bindings]
kind = "exec"
script = "tools/gen_bindings.js"
runtime = "js"
args = ["--format", "json"]
cwd = "."
inputs = ["idl/**/*.idl"]
outputs = ["generated/"]
limits = { time = "60s", memory = "256MiB", stack = "1MiB" }
needs = ["target:cpp_core#build"]
platform_set = "linux"

[tasks.copy_assets]
kind = "copy"
from = ["frontend/dist/"]
to = "out/www/"
needs = ["target:host#build"]
platform_set = "linux"

[tasks.link_lib]
kind = "link"
mode = "symlink"
from = "build/libengine.so.1"
to = "out/lib/libengine.so"
needs = ["target:cpp_core#build"]
platform_set = "linux"

[tasks.release_ready]
kind = "group"
needs = ["target:host#test", "task:gen_bindings", "task:copy_assets", "task:link_lib"]
```

Validation fails on unknown keys, absolute/escaping paths, build-semantic fields outside
tasks/process descriptors, duplicate/missing ids, unknown refs, bad bindings, ambiguous
bare ids, and cycles. `init` can generate this v1-valid skeleton.

## 3. Query, Plan, and Build (Target CLI)

```bash
polyorch init
polyorch doctor --verbose
polyorch graph --json
polyorch list --json
polyorch describe target:cpp_core --json
polyorch explain target:host --json
polyorch dependents target:cpp_core --json
polyorch plan target:host --json
polyorch build target:host --dry-run
polyorch build target:host --json
polyorch test target:host --json
polyorch run task:gen_bindings --json
polyorch clean target:host
```

- Query commands with `--json` always emit one JSON envelope
  `{schemaVersion, command, data, diagnostics}` even on failure (`data:null`+diagnostics+
  matching exit).
- Execution commands with `--json` always emit NDJSON ending `runFinished` (`runStarted`,
  `taskStarted`, `taskLog`, `taskDiagnostic`, `taskArtifact`, `taskFinished`,
  `runFinished`) with monotonic `seq`/`taskId`/timestamp; pre-run validation failure emits
  only terminal `runFinished` with diagnostics/exitCode.
- `plan`/`--dry-run` use only read-only probes (never execute project code/configure);
  full CMake File API data requires explicit configure; dry-run shows resolved commands,
  cwd, redacted env policy, inputs/outputs, bindings, platform.
- v1 scheduler is sequential deterministic topological order; native tools keep internal
  parallelism; `--jobs` >1 rejected until Phase 2 (jobserver/bounded adapters).
- Exit codes: `0` success (partial SKIP after executed task = `success_with_skips`),
  `1` task/timeout/cancel/internal failure, `2` usage/config/schema/lock/frozen/missing
  tool/platform prerequisite/plugin invalid, `3` valid unsupported capability no task run.
- `explain`/`dependents` cover graph/dependencies/planning/blocking/reverse graph; not
  cache-miss explanation.

## 4. Locked and Frozen Reproducibility

The default command resolves/probes, writes the portable per-platform lock atomically,
and may materialize envs. For CI/reproducibility:

```bash
# Fresh CI: release bundles pinned pixi; declared env materializes on demand from lock
polyorch doctor --locked
polyorch env install --locked     # explicit locked provisioning (provider materializeLocked)
polyorch build target:host --locked   # lock immutable, may materialize locked env
polyorch build target:host --frozen   # locked + PolyOrch no network/download/install/lock-env writes
```

- `polyorch.lock` is portable resolution per platform: explicit input digests, graph/
  adapter/provider identities, logical tool identities, environment snapshot incl.
  concrete QuickJS `2026-06-04`+snapshot, artifact plan; no output content digests; host
  paths/digests live in `.polyorch/local-state.json`/provenance.
- `--locked`/`--frozen` reject dev overrides; `system` fallback is explicit non-hermetic
  and rejected under `--frozen`; missing locked tools/env fail exit 2 before tasks.
- `--frozen` allows task outputs/logs/provenance writes under `.polyorch/runs/<run-id>/`
  (0700/0600), performs no PolyOrch network/download/install/lock/environment writes; host
  execution is not claimed OS-hermetic (native tools may still access host/network unless
  project enforces offline; Cargo gets `--locked --offline`; CMake configure explicit;
  never Pixi `--frozen` as freshness substitute).
- Canonical JSON digests use RFC 8785 JCS; comparison reformat-invariant; host A lock
  validates on host B; patch upgrades do not churn identity; QuickJS version mismatch
  rejected.

## 5. Built-in Operations and JS Scripts (Target Contract)

Copy/link atomics are exposed three ways from one Rust implementation on the fd-relative
confinement layer:

```bash
polyorch fs copy --from build/libengine.a --to stage/lib/libengine.a
polyorch fs link --mode symlink --from build/libengine.so.1 --to out/lib/libengine.so
```

A task script (`runtime = "js"`) runs in the embedded QuickJS runner:

```js
// tools/gen_bindings.js — target host API example (Phase 1a implemented; v0.1.0 release not shipped yet)
const ctx = polyorch.task; // read-only object: id/kind/cwd/platform/inputs/outputs/args
const ids = polyorch.fs.readFile("idl/schema.idl", { encoding: "utf8" });
polyorch.fs.mkdir("generated", { recursive: true });
polyorch.fs.writeFile("generated/schema.idl", ids); // only under declared outputs
polyorch.log("generated bindings for", ctx.platform);
```

- Host API: `polyorch.fs.copy`/`link` + readFile/writeFile (writes only declared outputs,
  atomic temp+rename)/mkdir/readDir/stat/remove/rename; workspace read; relative ES module
  imports only (no bare/node_modules/absolute/escape); no `std`/`os`/bytecode; no shell/
  child-process/network host binding.
- Deterministic profile: fixed UTC/locale, controlled clock/seeded PRNG; default limits
  via task `limits`/`timeout` (60 s/256 MiB/1 MiB stack/16 MiB buffer); throw/rejection/
  `polyorch.fail` maps to task failure exit 1 + stable diagnostic; logs bounded/redacted.
- Host scripts are NOT an OS-level sandbox (resource/fault isolation only; Docker/Podman
  ExecutionProvider Phase 2a-2); packaging/archive formats are done by adapter `pack`/
  native tool tasks, not built-in archive formats.
- Task security: default clean provider env + literal `env`; host vars only `pass_env`
  (missing fails hard); secrets only `secrets` (missing fails); precedence `task.env` >
  `secrets` > `pass_env` > provider env > platform defaults; streaming literal redaction
  `<redacted:NAME>` before logs/events/errors; encoded/binary/task-written artifacts not
  guaranteed (rotate on suspected leak); secret names only in provenance.
- Copy/link: fd-relative confinement (`openat2`/dirfd fallback), reject special/multi-link
  files, symlink only inside workspace, fixed glob dialect, non-empty directory replace
  fails (no merge), atomic replace only file/symlink/empty dir, setuid stripped.

## 6. Diagnostics and Platform Prerequisites (Target Contract)

Exit codes: `0` success/`success_with_skips`, `1` task/timeout/cancel/internal failure,
`2` usage/config/schema/lock/frozen/tool-missing/platform prerequisite/plugin invalid,
`3` valid unsupported capability no task run. Diagnostic codes are immutable
`POLYORCH_<AREA>_<SLUG>` strings with registry `schemas/diagnostics.json`, schema
`diagnostics.schema.json`; emitted object `{code,severity,message,help?,target?,task?,
related?,detail?}`; messages/help editable, secrets never emitted.

Platform IDs are canonical `os-arch` plus optional `requires_host` and structured
prerequisites beside the ID: `libc: glibc|musl|static`, `glibc_min`, libstdc++ symbol-
version floors for GLIBCXX/CXXABI, optional kernel/distro constraints. Phase 2c/3 checks
compare glibc `(major,minor)` PEP 600 semantics, GLIBCXX/CXXABI symbol versions, static/
musl rules, ELF class/machine; fail before execution/import with required-vs-found
PLATFORM diagnostics; v1 records release/artifact baseline and runs unconditional pinned
old-glibc smoke; no glibc bundling.

## 7. Dev Override and Release Pinning (Target Contract)

- Released CLI pinned by `.polyorch-version` exact `X.Y.Z` and wrapper `tools/polyorch`
  (parses locked/frozen/source/manifest before download, SHA-256 verify, private cache
  secure extraction, offline from cache, reverify cached binary, no frozen download).
- Local dev: `.polyorch.local.toml` `source = "../polyorch"` (gitignored) or
  `--source`/`POLYORCH_DEV_SOURCE`; rejected under locked/frozen; provenance marked `dev`
  with commit/dirty; dirty/untracked/submodule/dev-override states emit warnings and
  stay `dev`, while only a clean tagged commit with matching config/lock/script digests
  yields `release` (porcelain-v2 start/end checks); local provenance not signed.
- v1 release trust: GitHub Releases Linux x64 archive + `.sha256` (integrity only);
  dual license MIT OR Apache-2.0 + `THIRD_PARTY_NOTICES` (QuickJS MIT); measured Linux
  compatibility baseline + unconditional old-glibc smoke; Phase 2a-2 adds GitHub Immutable
  Releases, Artifact Attestations, and demand-driven package channels.

## 8. Building PolyOrch Itself (Contributor Bootstrap, D65; Target Contract)

End users of a released `polyorch` binary need no Rust, C compiler, or repository
bootstrap. `polyorch init`/`doctor` are project-facing commands, not repository setup.
On the new line, contributors use the single repo-root `./bootstrap.sh` (v1 Linux x64;
no `.bat`/`.ps1` until Windows CI in Phase 2c):

```text
./bootstrap.sh -h                 # usage, flags, env, exit codes; no network/tool checks
./bootstrap.sh                    # check -> compiler -> rustup/toolchain -> cargo build --locked
./bootstrap.sh --release          # build target/release/polyorch
./bootstrap.sh --mirror cn        # invocation-scoped China mirrors (opt-in)
./bootstrap.sh --install-compiler # unattended missing C compiler install (root/sudo)
./bootstrap.sh --no-install-compiler  # never mutate system packages
```

- Exit codes: `0` success/help, `1` prerequisite/build failure, `2` unknown argument.
- C compiler probe checks `CC` then `cc`/`gcc`/`clang` with a compile+link probe; an
  existing virtual environment (Dev Container/Nix/Pixi) is used directly. Missing
  compiler: interactive `[Y/n]` default yes runs the distro package-manager command
  (Debian/Ubuntu `build-essential`, Fedora/RHEL `gcc`, Arch `gcc`, Alpine `build-base`,
  SUSE `gcc`); non-interactive default does not mutate the system and exits 1 unless
  `--install-compiler` is passed. No system upgrade, shell rc/PATH/Cargo-config writes,
  existing compiler overwrite, or `curl|sh` compiler download.
- Rust: committed `rust-toolchain.toml` exact stable pin + rustfmt/clippy + minimal
  profile, committed `Cargo.lock`, workspace `rust-version` MSRV; bootstrap downloads a
  pinned `rustup-init` version+SHA-256 from `RUSTUP_UPDATE_ROOT` (official/mirror),
  verifies it, installs with `--no-modify-path`, then installs the pinned toolchain and
  builds. Product build needs no npm/pip/Pixi/Python; reruns are idempotent.
- `--mirror cn` uses TUNA rustup + RsProxy sparse crates only for that invocation and
  never writes `~/.cargo/config.toml`/shell config; OS package mirrors stay system-managed.
  Specifying a mirror persistently in user config is a user choice (snippet in
  CONTRIBUTING docs at Phase 1b). No auto geo-detection/default mirror.
- Optional zero-host-change route: run inside a Dev Container (or existing Nix/Pixi
  environment) with gcc + rustup; bootstrap detects and uses its `CC`. Built-in
  Zig/Pixi/Nix compiler downloaders are not v1 defaults; a private Zig compiler requires
  an explicit future option + new ruling. Repo bootstrap is dev tooling only and does not
  alter runtime `--frozen`/D62-S5 guarantees.

## 9. Polyglot Example Workspace (C/C++, Rust, C#, Python, JS/TS)

The tracked public example workspace lives at `examples/tutorial/` with manifest
`examples/tutorial/polyorch.toml`. Its first-phase core five stacks are C/C++ (CMake),
Rust (Cargo), C# (.NET), Python (uv), and JavaScript/TypeScript (pnpm); target ids are
`cpp`, `rust`, `dotnet`, `python`, `node_js`, and `node_ts`. Native manifests/locks stay
authoritative, and `[env.dev]` defaults to the committed `pixi.toml`/`pixi.lock`
binding (`provider = "pixi"`); multiple static `[env.*]` bindings can be declared and
selected per invocation with `--env <binding-id>` (for example `--env dev`). Target and
task commands run in the selected provider's clean environment (provider PATH and safe
activation variables only; `system` remains the explicit opt-in host fallback).

The committed environment provisions CMake/Ninja, C/C++ compilers, Cargo/Rust,
Python/uv, Node.js/pnpm, and the .NET 8 SDK on demand; native manifests/locks stay
authoritative (Node defaults to pnpm, with explicit `package_manager = "npm"` or
`"yarn"` selection available). Read-only queries work without materializing tools:

```bash
./polyorch.sh cli --manifest examples/tutorial/polyorch.toml list --json
./polyorch.sh cli --manifest examples/tutorial/polyorch.toml describe target:cpp --json
./polyorch.sh cli --manifest examples/tutorial/polyorch.toml plan target:rust --json
```

The same product commands work with a released/standalone binary, for example
`polyorch --manifest examples/tutorial/polyorch.toml list --json`; the repository front
door only resolves the local binary and forwards arguments.

Normal-mode build/test examples per stack (run from the repository root):

```bash
polyorch --manifest examples/tutorial/polyorch.toml build target:cpp
polyorch --manifest examples/tutorial/polyorch.toml test target:cpp
polyorch --manifest examples/tutorial/polyorch.toml build target:rust
polyorch --manifest examples/tutorial/polyorch.toml test target:rust
polyorch --manifest examples/tutorial/polyorch.toml build target:dotnet
polyorch --manifest examples/tutorial/polyorch.toml test target:dotnet
polyorch --manifest examples/tutorial/polyorch.toml build target:python
polyorch --manifest examples/tutorial/polyorch.toml test target:python
polyorch --manifest examples/tutorial/polyorch.toml build target:node_js
polyorch --manifest examples/tutorial/polyorch.toml test target:node_js
polyorch --manifest examples/tutorial/polyorch.toml build target:node_ts
polyorch --manifest examples/tutorial/polyorch.toml test target:node_ts
# run/pack/clean are supported for every tutorial target; run uses the first
# [project.scripts] entry for Python and the `start` script for Node.
# target:cpp has a demo config install prefix binding (dist/install/cpp).
polyorch --manifest examples/tutorial/polyorch.toml install target:cpp
polyorch --manifest examples/tutorial/polyorch.toml run target:cpp
polyorch --manifest examples/tutorial/polyorch.toml run target:python
polyorch --manifest examples/tutorial/polyorch.toml run target:node_ts
polyorch --manifest examples/tutorial/polyorch.toml clean target:dotnet
```

Automated contract tests validate schema/query/plan behavior and use a fake-tool boundary
for Python/Node/dotnet command mapping when real native toolchains are absent on the
host; the documentation states the real prerequisites without claiming local real-tool
verification for every stack. Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild, and
Colcon/ROS 2 public examples/tutorials are later scope; existing adapters and fixtures
remain unchanged. See [the public examples index](../examples/README.md) and
`examples/tutorial/README.md`.

## 9.1 Bindings and Web UI Example Workspace (Rust Core, C++ Utility, C ABI)

The tracked bindings workspace lives at `examples/bindings/` (`bindings-example`).
Its Rust core crate `rust_core` links the CMake C++ utility library `cpp_util`
through `build.rs`, exports a C ABI, and feeds C, C++, Python, C#, and JS/TS Node
binding examples. A `web_ui` target serves a zero-dependency browser TS/JS frontend
and calls the Node binding through a local Node HTTP server. Target ids are
`cpp_util`, `rust_core`, `c_binding`, `cpp_binding`, `python_binding`,
`csharp_binding`, `node_binding`, and `web_ui`; `clean` is an independent
inverse and does not rebuild target prerequisites. Each target has an `install`
action: `cpp_util`/`c_binding`/`cpp_binding` use native managed CMake install,
while `rust_core`/`python_binding`/`csharp_binding`/`node_binding`/`web_ui` bind
their standard `install` verb to a custom JS action (`packaging/install_member.js`,
outside the managed ledger) with exact per-target prefixes under
`dist/install/bindings/<target>/`. Build/test/pack/run/clean are target actions
only; four thin group tasks (`install_native`, `install_native_web`,
`install_python_csharp`, `install_all`, run via `polyorch run task:<id>`) alias
target install actions. TUI/`describe` show existing fields only; per-target
prefixes and `POLYORCH_INSTALL_PREFIX` are documented in the example README.

```bash
polyorch --manifest examples/bindings/polyorch.toml env install
polyorch --manifest examples/bindings/polyorch.toml build target:rust_core
polyorch --manifest examples/bindings/polyorch.toml run target:rust_core
polyorch --manifest examples/bindings/polyorch.toml test target:python_binding
polyorch --manifest examples/bindings/polyorch.toml test target:web_ui
polyorch --manifest examples/bindings/polyorch.toml run target:web_ui
polyorch --manifest examples/bindings/polyorch.toml install target:python_binding
polyorch --manifest examples/bindings/polyorch.toml run task:install_all
# optional parallel budget: total CPU job slots and outer target/task cap
polyorch --manifest examples/bindings/polyorch.toml run task:install_all --jobs auto --workers 2
polyorch --manifest examples/bindings/polyorch.toml clean-staging-root --dry-run --json
python3 examples/bindings/packaging/build_release.py --workspace examples/bindings
```

See [`../examples/bindings/README.md`](../examples/bindings/README.md) for the
directory structure, architecture diagrams, commands, and limits. Real-tool smoke:
`bash scripts/ci/test-examples-real.sh bindings`.

## 10. Self-Hosting Dogfood Configuration

The repository root carries a dogfood `polyorch.toml` with target `self`, adapter `cargo`,
manifest `Cargo.toml`, and profile `dev`. It binds `[env.dev]` with `provider = "pixi"` and
committed `pixi.toml`/`pixi.lock`, and `[exec.host]` with `provider = "host"`: project
tools materialize on demand from the lock, while execution remains explicit host-kernel
(not an OS-hermetic build claim).

After `./bootstrap.sh`, the repository front door is the shortest path:

```bash
./polyorch.sh cli -h
./polyorch.sh cli list --json
./polyorch.sh cli plan target:self --json
./polyorch.sh cli build target:self
```

Underlying product form (also works from a released binary):

```bash
polyorch --manifest polyorch.toml list --json
polyorch --manifest polyorch.toml plan target:self --json
polyorch --manifest polyorch.toml build target:self
```

`./polyorch.sh cli` runs from the repository root and looks up `POLYORCH_BIN`, then
`target/debug/polyorch`, then `target/release/polyorch`; a missing binary fails fast with a
`./bootstrap.sh` hint. The read-only query and plan paths resolve `target:self#build` through the existing Cargo
adapter without executing a build; normal-mode `build target:self` runs Cargo using the
host toolchain. `scripts/ci/validate-workspace-fixtures.py` validates the root config and
planted mutations in its self-test.

## 11. TUI Target View and Execution

`polyorch tui` is a thin frontend over the existing query and CLI execution engine. On an
interactive TTY with execution gates passing, it opens a full-screen interactive UI built
on `ratatui 0.29`/`crossterm 0.28.1` in the terminal's alternate screen; `--plain`,
non-TTY, CI, unavailable/dumb `TERM`, and `--dry-run` keep the line-oriented
snapshot/REPL. The repository front door provides `./polyorch.sh tui` (and static `-h`
help):

```bash
./polyorch.sh tui -h
./polyorch.sh tui
./polyorch.sh tui examples/tutorial
./polyorch.sh tui --manifest examples/tutorial/polyorch.toml
./polyorch.sh tui --plain --manifest examples/tutorial/polyorch.toml
```

`polyorch tui` treats a positional argument as the manifest path when `--manifest` is not
given; it may be a manifest file or a directory containing `polyorch.toml`, relative to
the invocation working directory or absolute.

The underlying product form works with a released/standalone binary too:

```bash
polyorch --manifest examples/tutorial/polyorch.toml tui
polyorch --manifest examples/tutorial/polyorch.toml tui --plain
```

For the public example workspace from an interactive terminal, run
`./polyorch.sh tui examples/tutorial` (or
`./polyorch.sh tui --manifest examples/tutorial/polyorch.toml`).

The full-screen UI shows a header with `execution: enabled` (or
`execution: disabled (<reason>)`) and counts such as `targets: 6  tasks: 0  envs: 1`,
then a responsive IDE shell at width >= 100 and body height >= 18: Workspace (top-left)
and Files (bottom-left) sidebar, Main (context Details, file preview, or editor) on the
right, and Logs below Main; narrow terminals fall back to Compact/Stacked/Single with four focusable views
(Workspace, Files, Main, Logs); focused Files renders full body and the footer exposes
a Files/Back toggle. Workspace Outline (`Targets (N)`, `Tasks (M)`, `Environments (N)`,
`Dependencies (N)`, `Execution (N)`; expanded target nodes show a default-collapsed
Actions group with Build/Test/Pack/Run/Clean plus `Needs`/`Used by`; unsupported
verbs stay listed `(disabled)` with `action disabled: <reason>`; action rows keep
parent target Details highlighted in the action bar and run (`target:<id>` with verb
`<verb>`) on Enter/click; tasks show
`Needs`/`Used by`; active env rows show `[active]`), Details (`selector`, `kind`, `adapter`,
`needs`, direct `dependents`, effective `platforms`/`platformSet`, resolved
`env`/`exec`/`deps` with `(default)` markers, doctor `tool`/`tool hint`; config nodes
show `provider`, `manifest`, `lockfile`, `environment`, `prefix`, `active`, `hint`),
Files preview/edit, Logs (`[follow|paused] [wrap|nowrap]`), and a status/hints footer
with mouse state (`mouse:on`, `mouse:off (--no-mouse)`, `mouse:unavailable (keys)`) and
`edit:<on|off>  all:<on|off>  zoom:<Pane|none>` indicators. The footer shows clickable contextual
action hints such as `Build b`, `Test t`, `Actions Ctrl-P`; underlined hints and
`Actions`/`Ctrl-P` open the context-aware Action Palette with current-selection actions
first. Config nodes are read-only (`read-only config node selected`). `--env
<binding-id>` selects the active binding shown by the TUI.

Tool panes collapse to one-line clickable stubs; collapsing both Workspace and Files
leaves a one-column W/F rail; Main is never collapsed and only supports zoom.
Pane title bars expose clickable fold and zoom buttons. Keys: `Tab`/`BackTab` cycle
visible panes; `z` toggles pane zoom; `h` folds or expands the focused tool pane;
`Enter`/`Space` expands a focused collapsed stub; `Ctrl-E` toggles the edit gate
(default off); `↑↓`/`j k` select or scroll, `PgUp`/`PgDn`/`Home`/`End` navigate,
`Enter`/`Space` open/toggle or jump or run a selected target action row,
`Left`/`Right` collapse/expand, `/` filters the
focused navigator, `F5`/`Ctrl-R` refreshes read-only queries, `x`/Ctrl-C cancels a
running execution (idle Ctrl-C exits 0), `Ctrl-Z` suspends outside Edit, `?` toggles
the scrollable `Keybindings` help overlay, `Esc` handles modal/filter/Main-back/status
precedence, and `q` quits after reaping any active child. Workspace execution keys
`b`/`t`/`p`/`r`/`c` build/test/pack/run/clean from Workspace focus or Main Details
(task supports run only (r); config nodes are read-only). Details also shows a fixed
Details action bar (`[Build b]` ... `[Clean c]`, task `[Run r]`, running `[Cancel x]`); click a
button or press `Left`/`Right` to focus one and `Enter` to run it (`Esc` clears focus;
narrow panes use compact `[b] [t] ...`). Disabled buttons keep the same reason as the
palette, Clean still requires confirmation, and no Configure button is shown (v1 has no
configure execution verb). In the Workspace tree, expanding a target reveals a
collapsed `Actions` group; its action rows execute the parent target verb on Enter or
mouse click while unsupported adapter verbs remain listed disabled with the same
`action disabled: <reason>` wording (`describe` now exposes the supported `verbs`).
Logs also show a fixed Logs action bar (`[Clear l]`, `[Follow f]`,
`[Wrap w]`, `[Top g]`, `[Bottom G]`; compact `[l] [f] [w] [g] [G]` when narrow): click a
button or use `Left`/`Right` focus plus `Enter`, with `l`/`g`/`G` direct keys; Clear
empties only the in-memory log view and keeps `.polyorch/runs` artifacts. Files keys: `n` new file,
`N` new folder, `F2` rename, `Delete` delete (with confirmation), `e` edit, `a` Show all.
Edit keys: printable text, `Enter` newline, `Tab` spaces, arrows/Home/End/PgUp/PgDn,
`Ctrl-S` save, `Ctrl-Z`/`Ctrl-Y` undo/redo, `Esc` exit with unsaved guard. Resize events
redraw safely from the IDE shell through Compact, Stacked, Single, and tiny/zero areas.

In Orca terminals (all six markers: `ORCA_TERMINAL_HANDLE`, `ORCA_PANE_KEY`,
`ORCA_APP_VERSION`, `ORCA_VERSION`, `ORCA_USER_DATA`, `ORCA_WORKSPACE_ID`;
empty-value presence counts), rendered file labels and Preview and Edit titles prepend
a one-cell blank braille-cell guard U+2800 whose layout accounts for that cell so
Orca's host file-link popup does not intercept TUI clicks; normal terminals render
labels unchanged. Mouse: click visible panes/rows and expander glyphs (Files directory clicks toggle
expand/collapse; double-clicking a file row previews it in Main without external tools), pane title fold/zoom buttons, collapsed stubs and the W/F sidebar rail,
reference jumps, target `Actions` group/action rows, Details and Logs action buttons, wheel hovered
panes, scrollbar thumb drag/track click on overflowing panes, underlined footer action
hints or `Actions`, and confirm/prompt popup controls; hidden/zoomed-sibling rects
are ignored, Edit swallows clicks except Main wheel scroll, and every mouse action has
a keyboard equivalent. Mouse capture intercepts terminal selection; use `--no-mouse`
(keyboard-only; scrollbar indicators remain visible) or the terminal bypass modifier
such as Shift/Option for copy-paste/clipboard selection. `--no-color` or non-empty
`NO_COLOR` disables colors while keeping semantic tokens and bold error/success styling.
The Action Palette opens with `Ctrl-P` or `:`, orders context actions first, filters by
title/id/shortcut, supports Up/Down and Enter/Esc, shows disabled reasons, has no quit
action, and requires confirmation for `clean`.

File management and editing are guarded: `[ro]` marks protected and no-write-bit
files, edit attempts report `protected state directory is read-only` or
`file is read-only`, main.edit stats the current path reporting `cannot check file:` or
`file is not a regular file`, and new-file prompts reject duplicates with
`file already exists`. default-visible dot directories such as
`.pixi`/`.polyorch`/`.git` are visible in Files by default, while protected state directories stay view-only even with Show all and edit
enabled, `--dry-run`/`--frozen` lock editing off (default/`--locked`
allow the explicit edit gate), all reads/writes use strict `FsRoot` primitives (no
symlink traversal), new files are memory-only drafts until exclusive first save, existing
files preserve LF/CRLF and final newline, binary/non-UTF-8/oversized/mixed-EOL files are
not editable, and saves refuse external changes/deletes (check-then-replace; no OS CAS).
Saves use core `WriteOutcome` states reported as `saved <rel>`,
`saved <rel> (durability best-effort)` (parent fsync unsupported), or
`saved <rel> (durability unconfirmed)` (parent fsync error, committed file kept);
Unsaved modal keys are `s/Enter save`, `d discard`, and `Esc cancel`.
Preview/edit content is sanitized before rendering, selected local file contents stay
memory-only and are never recorded in logs/status/events/provenance; no task, provider,
or plugin credentials are read by the TUI. Full-screen-only features (mouse, outline
expansion/references, task execution via `r`, filter, palette, scrollbars, suspend/resume)
are absent from line mode; task selectors remain available in the CLI and line mode.

Line mode (`--plain` or disabled fallback) prints the dashboard with `execution: enabled`
(or `execution: disabled (<reason>)`), a `Targets (N)` dependency tree, and counts. In
the public example workspace its representative transcript lines are:

```text
PolyOrch TUI (thin frontend)
execution: enabled
targets: 6  tasks: 0  envs: 1
Targets (6)
cpp [cmake] needs=-
dotnet [dotnet] needs=-
node_js [node] needs=-
node_ts [node] needs=-
python [python] needs=-
rust [cargo] needs=-
targets (6): cpp, dotnet, node_js, node_ts, python, rust
tasks (0): -
envs (1): dev
deps (0): -
exec (1): host
```

Read-only commands (`schema`, `list`, `graph`, `plan <selector>`, `describe <selector>`,
`doctor`, `artifacts`, `explain <selector>`, `dependents <selector>`) reuse the JSON query
contracts; `describe` adds `needs`, effective `platforms`/`platformSet`, resolved
bindings, and `defaulted` source markers (absent optional fields render `-`; inherited
values render `(default)`). Execution commands are `build|test|pack|clean <target-selector>` and
`run <target-or-task-selector>`; in the workspace used by the TUI PTY tests a line-mode
run looks like:

```text
> run task:hello
run start command=run mode=default platform=linux-x64 runId=...
task hello start kind=exec ref=task:hello
task hello success exit=0 duration=...
run success exitCode=0 tasks=1 runDir=.polyorch/runs/... provenance=.polyorch/runs/.../provenance.json
> quit
bye
```

Execution spawns the current `polyorch` executable with `--json` and forwarded mode flags;
the TUI renders canonical NDJSON events line-by-line and prefixes child stderr as
`stderr: <sanitized line>`. Execution is disabled with precedence `dry-run` -> `CI` ->
`TERM unavailable or dumb` -> `non-TTY`: for example `polyorch --dry-run tui` prints
`execution: disabled (dry-run)` and `error run: execution disabled (dry-run)` without
running tasks or writing workspace state. Piped/CI/non-TTY use stays read-only and
usable. Full-screen owns SIGINT/SIGTERM/SIGHUP and forwards cancellation to the child
process group; the child engine owns secret redaction and cleanup, and terminal
mode/alternate-screen state is restored on normal exit, cancellation, external signals,
and panics. `q` exits 0 after a failed or cancelled child; external signals exit 1 after
cleanup. Worker UI output stays bounded (256-item channel, 5000-line/8 MiB log cap).
Secret redaction is owned by the child CLI engine. Python, Node, and dotnet line/full
screen tests use fake tool boundaries; real native toolchains remain host-dependent.

## 12. Where to Go Next

- [`./architecture.md`](./architecture.md) — architecture baseline and diagrams
- [`./derived/cli.md`](./derived/cli.md) — CLI/config/task reference
- [`./derived/environment.md`](./derived/environment.md) — script runtime, platforms, Linux compatibility
- [`./derived/outline.md`](./derived/outline.md) — goals, non-goals, roadmap summary
- [`./plans/next-gen-orchestrator/PLAN.md`](./plans/next-gen-orchestrator/PLAN.md) — phases 0a/0b/1a/1b/2a-1/2a-2/2b/2c/3
- [`./plans/next-gen-orchestrator/DESIGN.md`](./plans/next-gen-orchestrator/DESIGN.md) — normative schemas/contracts
- [`./plans/next-gen-orchestrator/WHITEPAPER.md`](./plans/next-gen-orchestrator/WHITEPAPER.md) — decisions D56-D65

## Dependency Toolchains and `deps install` (D94)

Dependency providers can select an explicit toolchain environment and provider executable
source without changing native manifests:

```text
[defaults]
toolchain = "system"          # or "pixi"

[env.pixi]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[deps.fmt]
provider = "vcpkg"
manifest = "vcpkg.json"
triplet = "x64-linux"
toolchain = "system"
tool = "managed"              # pinned private vcpkg bundle
tool_version = "2026-11-30"

[deps.zlib]
provider = "conan"
manifest = "conanfile.py"
lockfile = "conan.lock"
profile = "conan-profile"
toolchain = "system"
```

- `polyorch tool install vcpkg@2026-11-30` installs the pinned repository snapshot +
  `vcpkg-tool` bundle; `tool verify`/`list`/`remove` stay offline/default-mode bounded.
- `polyorch deps install [--locked|--frozen] [deps-id...]` prewarms selected toolchain
  envs, auto-ensures managed vcpkg in default mode, initializes workspace-local Conan
  homes/profiles, and emits `deps-install` NDJSON/provenance events.
- Switch per invocation with `--env pixi --toolchain pixi`; unknown ids exit 2 and
  missing tools fail `POLYORCH_TOOL_MISSING` without host fallback.
- `--frozen` verifies existing env/tool/prefix/profile state without invoking tools or
  network; `doctor` and TUI Details report effective toolchain, source, tool, root/home
  and hints; Dependencies Details exposes Install (`i`) / Verify (`v`).

## External Source Notes (C2)

- QuickJS (official 2026-06-04, MIT) — https://bellard.org/quickjs/ (2026-12-21)
- RFC 8785 JCS — https://www.rfc-editor.org/rfc/rfc8785.html; JSON-RPC 2.0 — https://www.jsonrpc.org/specification
- PEP 600 glibc compatibility tags — https://peps.python.org/pep-0600/ (2026-12-21)
- Pixi lock/env/CI — https://pixi.sh/latest/workspace/lockfile, https://pixi.sh/latest/integration/ci/github_actions (2026-12-21)
- CMake File API/out-of-source — https://cmake.org/cmake/help/latest/manual/cmake-file-api.7.html, https://cmake.org/cmake/help/book/mastering-cmake/chapter/Getting%20Started.html (2026-12-21)
- Contributor bootstrap (D65) — vcpkg bootstrap https://raw.githubusercontent.com/microsoft/vcpkg/master/scripts/bootstrap.sh, uv CONTRIBUTING https://raw.githubusercontent.com/astral-sh/uv/main/CONTRIBUTING.md, cc-rs https://docs.rs/cc/latest/cc/, Rust/rustup https://doc.rust-lang.org/book/ch01-01-installation.html + https://rust-lang.github.io/rustup/overrides.html + https://rust-lang.github.io/rustup/environment-variables.html, mirrors https://mirrors.tuna.tsinghua.edu.cn/help/rustup/ + https://rsproxy.cn/, Dev Containers https://code.visualstudio.com/docs/devcontainers/containers (2026-12-21)
