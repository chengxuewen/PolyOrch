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

**Next-generation implementation on branch `next`: Phases 0a-2b passed locally;
Phase 2c local prerequisite/ELF and IDE scope landed with platform runners deferred;
T3-0 metrics basis landed; D78 adds the public five-stack example workspace, repo-root
dogfood configuration, and executable thin TUI; D80 adds the full-screen interactive
TUI with `--plain`/disabled line fallback; D81 adds mouse/scrollbar interactions,
responsive layouts, a unified Workspace Outline (Targets+Tasks plus read-only
Environments/Dependencies/Execution nodes with Needs/Used by), log wrap/follow, details
scroll, and a lightweight Action Palette; D82 adds `--env` binding switching, clean
provider environments, explicit Node package-manager selection, pixi-backed root/tutorial
defaults, and official release archives bundling pinned pixi.** The replacement is a Rust
workspace CLI (`polyorch`) driven by static TOML (`polyorch.toml`), delivered as a direct
replacement with no compatibility layer (D61/R1, LR1). Public v0.1.0 tag/release and
GitHub-hosted CI are not claimed. The old CMake helper surface remains on the old line, **maintenance-only** for the
ruled 90-day post-v0.1.0 window (LR2); old-line details remain in git history.

| | |
|---|---|
| Target stack (v0.1.0) | Rust CLI + closed static TOML schema; Linux x64 + Pixi; built-in CMake/Cargo/process adapters with capability cards; embedded official Bellard QuickJS `2026-06-04` with minimal JS host API; portable per-platform lock + local-state/provenance; fd-relative fs safety; four orthogonal extension faces + Phase 2a-1 four-face plugin protocol; core-computed provenance/artifacts/diagnostics; phase gates 0a/0b/1a/1b/2a-1/2a-2/2b/2c/3 |
| Decisions | D56-D81 in `.agents/memorys/decisions.md`; architecture baseline in `docs/architecture.md`; detailed contracts in `docs/plans/next-gen-orchestrator/DESIGN.md` |
| Documentation | Start at [`docs/README.md`](./docs/README.md) |
| Repository entry | `./polyorch.sh` (self-host `cli`/`tui`; governance `agents sync|check|status`, `mcp list|status|pins|setup|sync|index|enable|disable|usage`, `check [--strict]`, `ci`) |
| Gates | `bash scripts/check.sh --strict` (single leg census: `bash scripts/check.sh --list`); CI lanes `scripts/ci/run-lane.sh <lane>` in `.agents/memorys/status.md` |

Memory MCP workflow: MCP is read-only search; write durable memory directly to canonical
`.agents/memorys/**/*.md` via guarded edits (decisions append-only, secret precheck), then run
`./polyorch.sh agents sync` and `pixi run --manifest-path .agents/pixi.toml -e default memory-index`
(see [`docs/governance/memory-mcp-runbook.md`](./docs/governance/memory-mcp-runbook.md)).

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
  exporters; deliberate v1 boundaries keep cache/CAS/Bundle/Web out of v1 while D78 adds
  the executable thin TUI frontend and tracked public examples, D80 adds the
  full-screen interactive UI (ratatui 0.29/crossterm 0.28.1; `--plain` line fallback;
  no duplicate engine or credentials), and D81 adds the unified Workspace Outline
  (Targets+Tasks, Needs/Used by), mouse/scrollbar drag, log wrap/follow, details
  scroll, and Action Palette. D82 (2026-12-23) landed `--env` override, clean
  provider activation delivery, doctor bound-env metadata/tool checks, Node
  `package_manager`, root/tutorial pixi locks, bundled release pixi, and TUI
  Environments/Dependencies/Execution nodes.
- **Contributor bootstrap (D65).** Single repo-root `bootstrap.sh` for v1 Linux x64:
  side-effect-free `-h`/`--help`, A+ C compiler probe + consent-based distro-package
  auto-install (`--install-compiler`/`--no-install-compiler`), invocation-scoped
  `--mirror cn`, `--release`, and existing `CC`/virtual-env reuse; committed
  `rust-toolchain.toml`/`Cargo.lock`; no default Zig/Pixi/Nix downloader (optional Dev
  Container docs are the zero-host-change path). Released-binary users need no Rust/C
  compiler/bootstrap; `polyorch init`/`doctor` remain product commands.

## Repository Layout

```text
docs/                                 documentation hub — start at docs/README.md
  README.md                           documentation index and reading paths
  whitepaper.md                       frozen v1.0 record (historical; not working authority)
  architecture.md                     target design baseline (D56-D65) with diagrams
  tutorials.md                        workflow guide (CLI, examples, self-hosting, TUI)
  derived/                            working product surface: adapters, cli, environment, naming, competitive-analysis, outline
  modules/                            target internals reference: contract, workflow, errors, tests, surface inventory, third-party face
  reference/                          externally sourced profiles of related projects (research zone)
  governance/                         context budget, reuse-first projection, local memory runbook/evidence
  plans/agent-governance-port/        tracked governance port plan
  plans/next-gen-orchestrator/        whitepaper, architecture, design, plan (D56-D65) for the replacement line
crates/                               Rust workspace crates (config/core/lock/script/adapters/providers/cli)
examples/                             public example workspaces (tutorial five-stack workspace)
polyorch.toml                         repo-root dogfood configuration (pixi env, target:self)
schemas/                              versioned machine-contract schemas + diagnostic registry
vendor/                               vendored pinned third-party sources (quickjs/)
tests/                                contract/fixtures/negative/golden + quarantine.toml
scripts/                              gate/CI scripts, governance scripts, hooks
.agents/                              governance source: rules, memorys, skills, roles, teams, templates
.opencode/                            opencode configuration
Cargo.toml / Cargo.lock / rust-toolchain.toml   workspace manifest, lock, toolchain pin
AGENTS.md / SKILL.md / CONSTRAINTS.md generated/agent knowledge hubs
```

## Where to Start

| You are | Read |
|---|---|
| New to the project | [`docs/README.md`](./docs/README.md) — documentation hub |
| Evaluating the design | [`docs/architecture.md`](./docs/architecture.md), then [`docs/plans/next-gen-orchestrator/DESIGN.md`](./docs/plans/next-gen-orchestrator/DESIGN.md) |
| Implementing Phase 0/1 | [`docs/plans/next-gen-orchestrator/PLAN.md`](./docs/plans/next-gen-orchestrator/PLAN.md), [`docs/tutorials.md`](./docs/tutorials.md) |
| Running the examples | [`examples/README.md`](./examples/README.md), [`docs/tutorials.md`](./docs/tutorials.md); `./polyorch.sh cli --manifest examples/tutorial/polyorch.toml list --json` or `./polyorch.sh tui examples/tutorial` |
| An agent working here | [`AGENTS.md`](./AGENTS.md) — knowledge base and binding rules |
| Looking for a skill | [`SKILL.md`](./SKILL.md) — skills registry |

## License

MIT OR Apache-2.0 — see [`LICENSE-MIT`](./LICENSE-MIT) and
[`LICENSE-APACHE`](./LICENSE-APACHE). The old line remains Apache-2.0 (`LICENSE`).

The 58 `xmake-*` / `xrepo-*` skills under `docs/reference/xmake-skills/` (retired from the
skill loader 2026-10-08; reference corpus) are third-party content under the same license,
vendored from `xmake-io/xmake-skills`; their provenance, pinned commit, and modification
statement are recorded in
[`docs/reference/xmake-skills/XMAKE-ATTRIBUTION.md`](./docs/reference/xmake-skills/XMAKE-ATTRIBUTION.md).
