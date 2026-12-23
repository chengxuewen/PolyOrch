# D82 Toolchain, Environment, and Package Manager Integration Plan

> **Status: adjudication closed (10/10 rulings recorded 2026-12-23); implementation
> pending explicit approval.**
> No implementation task starts until the user approves the task plan below.
>
> **For agentic workers:** After approval, execute tasks with the selected
> execution skill; each task starts with failing tests/contract updates and ends with
> fmt/clippy/targeted tests and a DCO commit on branch `next`.

**Goal:** Make PolyOrch's environment, compiler, and package-manager story coherent across
the repository self-host target, the public tutorial workspace, release artifacts, and the
TUI: a bundled `pixi` can provision self-contained tool environments for C/C++/CMake,
Rust/Cargo, C#/dotnet, Python/uv, and JS/TS while PolyOrch stays a thin orchestrator over
native tools.

**Architecture:** Keep PolyOrch as the orchestrator; native tools remain authoritative.
Bundled `pixi` provides the pinned environment manager binary; project `pixi.toml` and
`pixi.lock` remain the environment source of truth; providers return explicit clean env
deltas; adapters invoke native build tools from the selected environment; TUI displays
resolved bindings and read-only doctor status. Closed static TOML and single-provider
binding rules remain; no silent fallback or second package lock.

**Tech stack:** Rust 2021 workspace, existing provider/adapter boundary, embedded
official Bellard QuickJS `2026-06-04`, `ratatui 0.29`/`crossterm 0.28.1`, Linux x64
first.

**Spec:** this plan, `.agents/memorys/decisions.md` D81 and the D82 decision to be
appended after adjudication closure, `docs/derived/environment.md`,
`docs/derived/adapters.md`, `docs/derived/cli.md`, `docs/architecture.md`.

## Adjudication Summary (user-adjudicated one by one, 2026-12-23)

| # | Decision | Ruling | Key note |
|---|---|---|---|
| 1 | TUI environment/toolchain/package-manager display scope | **B** | Workspace Outline adds selectable/filterable `Environments`, `Dependencies`, and `Execution` nodes (zero-count may be hidden or `-`), and target/task Details also show resolved `env/exec/deps` plus doctor-derived tool hints; read-only queries only, no new tab. |
| 2 | How env provider variables reach native target builds | **A** | Target adapters use the selected provider's clean environment delta exactly like tasks: PATH is the provider environment only; missing tools fail instead of silently using host tools; `system` remains the explicit host fallback. |
| 3 | Default environment for `examples/tutorial` | **A** | Default tutorial switches to `pixi` with committed `pixi.toml` + `pixi.lock`; all six tutorial targets share the self-contained environment. |
| 4 | Default environment for the repository self-host target | **A** | Root `polyorch.toml` also defaults to a pixi environment for `target:self`; `bootstrap.sh` remains the contributor entry point (contributors are not forced to use pixi). |
| 5 | Release distribution and bundled pixi | **A** | Official release packages include a `pixi` executable by default; do not bundle `pixi-unpack` or pre-packed environments by default; fully offline prepared environments stay deferred. |
| 6 | Python and pip support | **A** | Python adapter stays on `uv` + `uv.lock`; PyPI/pip-style packages use pixi `pypi-dependencies`; no `provider = "pip"` and no adapter mode for plain `requirements.txt` (use an exec task or migrate to pyproject + uv). |
| 7 | Tool provisioning and download timing | **A** | Bundled `pixi` provisions project tools on demand from committed `pixi.toml`/`pixi.lock` into the shared package cache/project environment; do not bundle all compilers/tools; extend PolyOrch managed store only for pixi/uv as already scoped; `plan`/`--dry-run`/`--frozen` remain read-only/no-download. |
| 8 | Compiler/toolchain configuration and switching | **B** | Declare multiple static `[env.*]` bindings; add global `--env <binding-id>` override for a run (build/test/pack/run/clean/TUI/doctor); selected binding drives lock/frozen/provenance and TUI display; no per-target compiler/raw-flag fields; pixi/conda activation variables (`CC`/`CXX`/`CMAKE_ARGS`/flags) must propagate into the clean target environment. |
| 9 | Package-manager selection per ecosystem | **B** | Keep adapter defaults; add explicit typed `package_manager` selection to the Node adapter (`pnpm` default, `npm`, `yarn`) with per-manager lock validation/commands/fixtures; Python stays `uv` (ruling 6), Rust `cargo`, C# `dotnet/NuGet`, other adapters unchanged; no lockfile auto-detection and no broader ecosystem selector now. |
| 10 | Cache, offline, and switching semantics | **A** | Keep existing `default`/`--locked`/`--frozen` tiers: default/`--locked` may materialize and download missing pixi packages on real execution, `plan`/`--dry-run` are read-only, `--frozen` verifies/uses only an already-prepared environment with no network/install/writes; `polyorch env install` prewarms; use pixi's standard shared cache and `.pixi/envs`; no new `--offline` flag and no pre-packed environment bundles now; `--env` selects the active binding and TUI/docs show it read-only. |

No adjudication was skipped; ruling order was 1-10, all confirmed by the user on
2026-12-23. No implementation task has started.

## Implementation Task Slices (pending user approval)

1. **Environment propagation and `--env` override:** propagate pixi/conda activation
   variables (`CC`/`CXX`/`CMAKE_ARGS`/flags) plus deps env into clean target adapters,
   add global `--env <binding-id>` resolution/override, doctor checks against bound env
   paths and C/C++ compiler availability, with unit/integration/negative tests.
2. **Node package-manager selector:** typed explicit `package_manager` (`pnpm`/`npm`/
   `yarn`; default `pnpm`) with per-manager lock validation/commands/workspace handling,
   fixtures, locked/frozen tests, and docs; Python stays uv.
3. **Pixi environments and locks:** add root and `examples/tutorial` `pixi.toml`/
   `pixi.lock` (Rust 1.100.1+rustfmt/clippy, C compiler, CMake/Ninja, Python+uv,
   Node+pnpm, dotnet 8 SDK as compatible), switch defaults to pixi where ruled, keep
   `bootstrap.sh` unchanged, adapt d78/d78_selfhost tests to fake/prepared pixi
   boundaries, verify six tutorial targets and root self build on Linux x64.
4. **Bundled pixi release:** include pinned pixi executable in release artifacts with
   license notice/checksum/attestation coverage, lookup/override rules, tests; update
   architecture documents that previously said tool binaries are never bundled.
5. **TUI environment/tool display:** add `Environments`/`Dependencies`/`Execution`
   outline nodes (hide/show zero counts consistently), target/task Details resolved
   bindings, active `--env` marker, read-only doctor tool/status hints, mouse/filter/
   keyboard support, docs contract + acceptance/negative proofs/evidence record.

## Global Constraints

- Work on branch `next`; no push, public release, or remote CI claim; commits DCO-signed and
  C9-shaped. Repository artifacts stay English (C4); chat Chinese.
- Preserve closed static TOML, typed selectors, single-provider bindings, and explicit
  typed `needs`; no implicit provider fallback list, no raw compiler flags in
  `polyorch.toml`, no second package lock.
- Keep TUI thin: reuse `query_data`, `doctor`, and existing execution engine; no TUI-side
  installs or duplicate scheduling/redaction.
- Keep `bootstrap.sh` as the D65 contributor entry point; repository config changes do not
  force contributors to install pixi.
- Bundled pixi is a release artifact addition and overrides the prior
  `docs/architecture.md` "tool provider binaries never bundled" statement only for pixi;
  it still requires notices, checksums/attestations, and release tests.

## Open Items / Known Risks

- Verify conda-forge linux-64 resolution for Rust `1.100.1` including `rustfmt`/`clippy`,
  a C/C++ compiler, CMake/Ninja, Python + `uv`, Node + `pnpm`, and dotnet 8 SDK compatible
  with the tutorial `net8.0` target before committing `pixi.lock` files.
- Design bundled-pixi lookup/extraction/override behavior, license notices (BSD-3-Clause),
  release checksum/attestation coverage, and size impact (local static pixi is about
  77 MB uncompressed).
- Implement clean-env target adapter delivery, doctor checks against bound environment
  paths plus C/C++ compiler checks, and TUI outline/details nodes with tests and planted
  negative proofs.
- Deferred: pre-packed environment archives with `pixi-pack`/`pixi-unpack`, fully offline
  environment bundles, plain-`requirements.txt`/pip adapter support, and any `pip`
  environment provider.
