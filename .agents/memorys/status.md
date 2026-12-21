# PolyOrch — Status

> Resident digest (<8,000 bytes). Present state first; detail lives in
> `history-archive.md`, `decisions.md` (+ `decisions/`), `pitfalls.md`, and `backlog.md`.

## Project

| Field | Value |
|---|---|
| Name | PolyOrch |
| Path | `DEVSYS/PolyOrch` |
| Domain | Polyglot monorepo build orchestration |
| Brand / CLI | `PolyOrch` / `polyorch` |
| Official acronym | **PBOS** (Polyglot Build Orchestration System) |
| Target stack | Next-generation Rust CLI + static TOML (`polyorch.toml`), embedded QuickJS single JS script stack, built-in `copy`/`link` operation registry, four orthogonal extension faces; Linux x64 + Pixi v1 (D56-D62; not implemented yet) |
| Current source tree | Old CMake helper surface (`cmake/`, old `tests/`, `examples/`) = old line maintenance-only (D16/D61/R1) until branch `next` cutover |
| Vendored deps | 58 Xmake agent skills (Apache-2.0, pinned commit `ef67caa`), retired to `docs/reference/xmake-skills/` (D31), C5-verified; see `XMAKE-ATTRIBUTION.md` |
| Language policy | English for all artifacts; Chinese only in AI chat, `.omo/` plan docs, and `README_zh.md` — C4 |
| Git | `main`; development branch `feat/agent-governance-port`; replacement line uses long-lived branch working name `next` |

> Working-copy location is intentionally not stated here (C6); see D10 and the git-excluded plan zone.

## Phase

**Target architecture and docs revised; implementation not started.** D56-D62 define the
direct replacement: Rust CLI/TOML, explicit typed `needs`/static config, embedded QuickJS
JS script stack with isolated runner and single operation registry (`copy`/`link` leaf
CLI + JS host), four orthogonal extension faces, lock/frozen/provenance/diagnostics,
structured platform prerequisites/Linux compatibility model, host-first tools with narrow
Phase 2 managed store (`pixi`/optional `uv`), and measured Phase 2/3 boundaries (no v1
cache/CAS/Bundle/TUI/Web/IDE). Project docs (`docs/architecture.md`, `docs/derived/`,
`docs/modules/`, `docs/tutorials.md`, `docs/README.md`, root README/AGENTS/constraints)
were aligned to D56-D62 on 2026-12-21. Old CMake line remains maintenance-only; Phase 0/1
work (branch creation/cutover plan, Rust workspace, schemas, vendored QuickJS build lane)
has not started.

## Modules (Target vs Current)

| Area | What |
|---|---|
| Target core modules | `polyorch-config` static TOML/schema; `polyorch-core` graph/planner/scheduler/operations/provenance; `polyorch-script` embedded QuickJS + JS host + isolated runner; `polyorch-adapters` (v1 CMake/Cargo/process); `polyorch-providers` (v1 Pixi); `polyorch-cli`/`polyorch-lock`; `schemas/` versioned contracts; see `docs/modules/00-overview.md` and DESIGN §1 |
| Current old-line modules | `cmake/PolyOrch{Rust,FindRust,Python,Node,VSCodeDebug,Pixi,Option,...}.cmake` helpers, old `tests/`/`examples/` — maintenance-only; historical function inventory in git history, not part of new core contract |
| Scripts / governance | `polyorch.sh` front door, `scripts/check.sh`, `gate.sh`, governance under `scripts/agents/`; `.agents/` rules/memory/skills/roles/teams |

## Verification

| Check | Command | Result |
|---|---|---|
| Governance gates | `bash scripts/check.sh --strict` | ok=25 skip=0 optional_skip=1 fail=0 (2026-12-21; 26 legs; optional `legacy-gate` skipped because `ninja cxx cargo` absent on host) |
| Old-line CMake unit suite (baseline) | `bash tests/run.sh` | pass=84 fail=15 skip=50 on 2026-12-18 host baseline (environment-conditioned; old line only) |
| Full old-line gate | `bash scripts/gate.sh` | C1-C6 conventions + old-line suites; requires host product prerequisites |
| Next-generation tests | not available | Implementation not started; test plan in `docs/modules/04-testing-strategy.md` and DESIGN §9 |
| Historical verification records | `history-archive.md` | verbatim pre-2026-12-18 status log |

## Open Items

- [ ] **Next-generation implementation (D56-D62)**: Phase 0/1 not started (branch `next` topology, dual license, Rust workspace skeleton, frozen draft schemas/diagnostic registry, vendored QuickJS build lane, CLI contract tests, benchmark harness, representative fixture, v0.1.0 release pipeline).
- [ ] **D62 implementation details**: exact pinned QuickJS version/upgrade policy; JS host binding final names/flags/`.d.ts` generation; resource-limit defaults; `link` field spellings/Windows diagnostics; platform prerequisite schema spellings/version parser/ELF scanner/libstdc++ probe/`distro_constraint` grammar; release glibc/libstdc++ measured baseline.
- [ ] **Phase 0/admin details**: final branch name/migration guide content/old-line maintenance window end; first `v0.1.0` release credentials; managed catalog entries/update automation; attestation workflow/wrapper verification UX; diagnostic code registry contents/`migrate` details; benchmark target numbers.
- [ ] **Phase 3 candidates (trigger-gated + new ruling)**: task cache, affected analysis, remote execution/cache, WASM plugins, offline mirrors/SBOM, Bundle/CAS + future CacheBackend/BundleStore, Starlark/Pkl/CUE, selective Bazel/Buck2 evaluation.
- [ ] **T-H7 legacy-knob removal gate (old line)**: remove `PolyOrch_{RUST,NODE,PYTHON}_VSCODE_DEBUG` compat reads when zero grep hits and one minor cycle.
- [ ] **Old-line deferred items (maintenance)**: D10.4 residual; python face beta corpus; Rust deferred register; O2/O5 whitepaper claims; Guild/CLion DAP claim review.
- [x] **O4**: closed 2026-11-04 by dual-track tool supply (Conan in dedicated Pixi env; vcpkg-tool via third-party face); see `history-archive.md:297-300`.
- [x] **OpenSpec coverage**: six `openspec-*` skills removed under D55 (CLI absent; no OpenSpec adoption).
- [x] **Docs aligned to D56-D62**: architecture/derived/modules/tutorials/README/AGENTS/constraints/status revised 2026-12-21 (D63).

## History

Pre-2026-12-18 status detail (old-line modules, verification logs, resolved items) is preserved
verbatim in `.agents/memorys/history-archive.md`. Decisions live in
`.agents/memorys/decisions.md` + `decisions/`; pitfalls in `.agents/memorys/pitfalls.md`;
agent-system backlog in `.agents/memorys/backlog.md`.
