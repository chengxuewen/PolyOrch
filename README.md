# PolyOrch

**English** | [Chinese](./README_zh.md)

> **A scalable build orchestrator for polyglot monorepos.**
>
> *Adapter-based integration for heterogeneous build systems, environments, and package managers.*
>
> **面向多语言 monorepo 的可扩展构建编排器。**

PolyOrch orchestrates a polyglot monorepo — many languages, many build systems, one
orchestration graph — without replacing native build tools or package managers. Native
manifests remain authoritative; PolyOrch owns connection, ordering, environment resolution,
bounded execution, lock/frozen behavior, diagnostics, and provenance.

## Status

**Target architecture defined (D56-D65); next-generation implementation not started yet.**
The replacement is a Rust workspace CLI (`polyorch`) driven by static TOML
(`polyorch.toml`), delivered as a direct replacement on a new long-lived branch (working
name `next`) with no compatibility layer. The source tree on this branch still contains
the old CMake helper surface, which is **maintenance-only** under D61/R1 until the v0.1.0
cutover; old-line implementation details remain in git history and the decision ledger.

| | |
|---|---|
| Target stack (v0.1.0) | Rust CLI + closed static TOML schema; Linux x64 + Pixi; built-in CMake/Cargo/process adapters with capability cards; embedded official Bellard QuickJS `2026-06-04` with minimal JS host API; portable per-platform lock + local-state/provenance; fd-relative fs safety; four orthogonal extension faces + Phase 2a-1 four-face plugin protocol; core-computed provenance/artifacts/diagnostics; phase gates 0a/0b/1a/1b/2a-1/2a-2/2b/2c/3 |
| Decisions | D56-D65 in `.agents/memorys/decisions.md`; architecture baseline in `docs/architecture.md`; detailed contracts in `docs/plans/next-gen-orchestrator/DESIGN.md` |
| Documentation | Start at [`docs/README.md`](./docs/README.md) |
| Governance entry | `./polyorch.sh` (`version`, `init`, `agents sync|check|status`, `mcp status|pins|setup|sync|index`, `check [--strict]`, `ci`, `gate`; other tasks forward to `.agents/pixi.toml` under `POLYORCH_TOOLCHAIN=auto|pixi|native`) |
| Gates | `bash scripts/check.sh --strict` (single leg census: `bash scripts/check.sh --list`); current old-line product suite baseline remains environment-conditioned in `.agents/memorys/status.md` |

Key target decisions:

- **Native tools own builds; PolyOrch owns orchestration.** `polyorch.toml` is static
  connection/orchestration data only; cross-target edges are explicit typed `needs`
  (`target:`, `task:`, `artifact:`) with no auto-inferred cross-target graph edges or TOML
  condition/interpolation language.
- **Single embedded QuickJS JS script stack.** Vendor-pinned official Bellard QuickJS
  `2026-06-04` snapshot is statically linked into `polyorch` and runs JS/ES module tasks in
  a same-binary isolated runner with default limits (time/memory/stack/ticks/log buffer),
  deterministic profile, workspace-only modules and read-only task context + declared-
  output writes; bytecode/std/os disabled; update/CVE/fuzz/ASan/license notices owned. No
  external Python/Node/Lua orchestration runtime; runner is resource/fault isolation, not
  an OS security sandbox; Boa rejected; Starlark backlog-only.
- **One operation registry for built-in atomics.** `copy` and filesystem `link`
  (symlink/hardlink, workspace-confined) are implemented once in Rust and exposed as TOML
  tasks, leaf CLI (`polyorch fs copy`/`fs link`), and generated JS host bindings
  (`polyorch.fs.*` + `.d.ts`). Packaging formats/compiler-link work remain native-tool or
  graph-task responsibilities.
- **Four orthogonal extension faces.** BuildAdapter, Toolchain/EnvironmentProvider,
  DependencyProvider, ExecutionProvider; first-party Rust traits in v1, external
  JSON-RPC 2.0/stdio in Phase 2 after protocol freeze. Host-first tool discovery with a
  narrow Phase 2 managed store (`pixi`/optional `uv`) only.
- **Platform/Linux compatibility.** Canonical `os-arch` platform IDs plus optional
  structured prerequisites beside the ID (libc/glibc/libstdc++/kernel/distro/macOS/MSVC);
  pre-run checks use glibc `(major,minor)` PEP 600 semantics, `GLIBCXX_*` symbol versions,
  static/musl rules, and stable PLATFORM diagnostics. v1 validates `linux-x64` only; no
  glibc bundling; no unverified architecture claims.
- **Honest guarantees and portability.** `polyorch.lock` is portable per-platform resolution
  only (host paths/digests in local state/provenance); `--locked` asserts lock without
  writing but may provision locked envs; `--frozen` adds no PolyOrch network/download/
  install/lock-env writes and requires locked/verified providers (allowed task outputs/logs/
  provenance; host execution not claimed OS-hermetic; system never silently substituted);
  `plan`/`--dry-run` use only read-only probes (explicit configure separate).
- **Closed schema, plugins, staged delivery.** Closed static TOML v1 (single-provider
  bindings, `platform_sets`, typed selectors, no free-form metadata); unified selectors and
  four versioned machine contracts; `init`/`doctor`/`dependents`/`clean`; Phase 0 split into
  0a decisions/basis -> 0b freeze gate, Phase 1 into 1a core -> 1b release/adoption, Phase 2
  into 2a-1 protocol/fixtures -> 2a-2 providers/store/parallel/attestations/SARIF+JUnit
  exporters; deliberate v1 boundaries keep cache/CAS/Bundle/TUI/Web/IDE out of v1.
- **Contributor bootstrap (D65, planned on `next`).** Single repo-root `bootstrap.sh` for
  v1 Linux x64: side-effect-free `-h`/`--help`, A+ C compiler probe + consent-based
  distro-package auto-install (`--install-compiler`/`--no-install-compiler`),
  invocation-scoped `--mirror cn`, `--release`, and existing `CC`/virtual-env reuse;
  committed `rust-toolchain.toml`/`Cargo.lock`; no default Zig/Pixi/Nix downloader
  (optional Dev Container docs are the zero-host-change path). Released-binary users
  need no Rust/C compiler/bootstrap; `polyorch init`/`doctor` remain product commands.
  On this old branch `./bootstrap.sh` is governance/pixi only and is not carried.

## Repository Layout

```text
docs/                                 documentation hub — start at docs/README.md
  README.md                           documentation index and reading paths
  whitepaper.md                       frozen v1.0 record (historical; not working authority)
  architecture.md                     target design baseline (D56-D65) with diagrams
  tutorials.md                        target workflow guide (not executable yet)
  derived/                            working product surface: adapters, cli, environment, naming, competitive-analysis, outline
  modules/                            target internals reference: contract, workflow, errors, tests, surface inventory, third-party face
  reference/                          externally sourced profiles of related projects (research zone)
  governance/                         generated context budget + reuse-first projection
  plans/agent-governance-port/        tracked governance port plan
  plans/next-gen-orchestrator/        whitepaper, architecture, design, plan (D56-D65) for the replacement line
cmake/                                old-line CMake helper surface (maintenance-only; retired with D16/D61 cutover)
tests/                                old-line CMake fixture suites (maintenance-only)
examples/                             old-line example families (maintenance-only)
pkg-deps/                             package-source fixtures (old-line maintenance)
scripts/                              activation trio, polyorch.sh front door, gates, governance scripts
.agents/                              governance source: rules, memorys, skills, roles, teams, templates
.opencode/                            opencode configuration
CMakeLists.txt                        old-line project version source (until cutover)
AGENTS.md / SKILL.md / CONSTRAINTS.md generated/agent knowledge hubs
```

## Where to Start

| You are | Read |
|---|---|
| New to the project | [`docs/README.md`](./docs/README.md) — documentation hub |
| Evaluating the design | [`docs/architecture.md`](./docs/architecture.md), then [`docs/plans/next-gen-orchestrator/DESIGN.md`](./docs/plans/next-gen-orchestrator/DESIGN.md) |
| Implementing Phase 0/1 | [`docs/plans/next-gen-orchestrator/PLAN.md`](./docs/plans/next-gen-orchestrator/PLAN.md), [`docs/tutorials.md`](./docs/tutorials.md) |
| An agent working here | [`AGENTS.md`](./AGENTS.md) — knowledge base and binding rules |
| Looking for a skill | [`SKILL.md`](./SKILL.md) — skills registry |

## License

Apache-2.0 — see [`LICENSE`](./LICENSE). The next-generation replacement line plans dual
MIT OR Apache-2.0 licensing for the new Rust workspace (D56/D61).

The 58 `xmake-*` / `xrepo-*` skills under `docs/reference/xmake-skills/` (retired from the
skill loader 2026-10-08; reference corpus) are third-party content under the same license,
vendored from `xmake-io/xmake-skills`; their provenance, pinned commit, and modification
statement are recorded in
[`docs/reference/xmake-skills/XMAKE-ATTRIBUTION.md`](./docs/reference/xmake-skills/XMAKE-ATTRIBUTION.md).
