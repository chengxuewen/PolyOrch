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
| Stack | CMake helper surface (D16 + D3 amendment 2026-09-23: the Lua/Xmake-addon form is retired); environment: Pixi; xmake = reference corpus + package-management source |
| Vendored deps | 58 Xmake agent skills (Apache-2.0, pinned commit `ef67caa`), retired to `docs/reference/xmake-skills/` (D31), C5-verified; see `XMAKE-ATTRIBUTION.md` |
| Language policy | English for all artifacts; Chinese only in AI chat and plan docs under `.omo/` — C4 |
| Git | `main`; development branch `feat/agent-governance-port` |

> Working-copy location is intentionally not stated here (C6); see D10 and the git-excluded plan zone.

## Phase

**Design landed; implementation in force.** Whitepaper v1.0, 12 verified project profiles,
the architecture baseline (`docs/architecture.md`), and the module reference (`docs/modules/`)
are in place. The CMake helper surface (`cmake/`, `scripts/`, `tests/`, `examples/`) is the product.
The agent-governance port P1-P3 governance core landed on `feat/agent-governance-port` (D52-D54; see `docs/plans/agent-governance-port/PLAN.md`). The next-generation replacement plan/architecture/design are recorded under `docs/plans/next-gen-orchestrator/` (D56-D62; proposal, not implemented).

## Modules

| Module | What |
|---|---|
| `cmake/PolyOrchRustHelpers.cmake` | Rust build-graph API: build/import/test/run/clean/install(+export), LIB/EXAMPLE kinds, cross routing, debug rows, source mount; opt-in aggregate only when `PolyOrch_RUST_AGGREGATE_NAME` is set |
| `cmake/PolyOrchFindRust.cmake` | Rust toolchain layer: toolchain setup/executable injection, rustup proxy handling, toolchain/version gates, triple/artifact naming, staging/env/linker helpers, tool bootstrap |
| `cmake/PolyOrchPythonHelpers.cmake` | Python face (D32): three-tier discovery, run buttons, debugpy rows/spec, gate-gated spec registration, source mount, JUST_MY_CODE option |
| `cmake/PolyOrchNodeHelpers.cmake` | Node/npm/pnpm bridge (D29): setup, workspace import, build/test/run, debug plane, source mount, rule PATH wrapping |
| `cmake/PolyOrchVSCodeDebugHelpers.cmake` | Shared `.vscode` managed-region machinery (rust/node/python/native faces), knob family `PolyOrch_VSCODE_DEBUG_*` |
| `cmake/PolyOrchPixiHelpers.cmake` | Single pixi CMake module: find/tool/install/env/activate/scripts/setup/report/bootstrap + manifest-mutating actions |
| `cmake/PolyOrchOptionHelpers.cmake` | `polyorch_option` knobs (DEPENDS/EMIT_IF/OR_CONDITION/SET/SET_NEGATE/VERIFY, expressions, INPUT overrides) |
| `scripts/` | Activation trio (`pixi.sh`/`.bat`/`.ps1`), front door `polyorch.sh`, gate/test entry points, governance scripts under `scripts/agents/` |
| `examples/` | 21 fused/remote examples (pixi routes, rust/node/python faces, third-party recipes) |
| `tests/` | `run.sh` + CTest registration; `cmake -P` case suites with `# requires:` capability gates and skip-contract tripwires |

## Verification

| Check | Command | Result |
|---|---|---|
| CMake unit suite (baseline) | `bash tests/run.sh` | pass=84 fail=15 skip=50 on 2026-12-18 host baseline (environment-conditioned; recorded before the governance port) |
| Full gate | `bash scripts/gate.sh` | C1-C6 + suites (offline/e2e/matrix/ctest; run after changes) |
| Governance plan | `docs/plans/agent-governance-port/PLAN.md` | tracked plan; adjudications R1-R3/R1-R8 recorded |
| Governance gates | `bash scripts/check.sh --strict` | ok=25 skip=0 optional_skip=1 fail=0 across 26 legs (2026-12-18; `tree-hygiene` + `inventory` added; `legacy-gate` optional skip: ninja/cxx/cargo absent); `test_agents.py` 15/15; C1-C6 pass; `check-entry.sh`, LSP tests, and MCP handshakes pass |
| Historical verification records | `history-archive.md` | verbatim pre-2026-12-18 status log |

## Repo Audit

- **2026-12-18 — Full scan (full=1, quick=0):** gates green (`check.sh --strict` ok=23 at scan, optional_skip=1 `legacy-gate`; `test_agents.py` 15/15; C5 manifest 0 drift; agent-lint 6 roles/3 teams 0 findings). Findings: HIGH 1 — AGENTS.md STRUCTURE/metadata/commands stale vs tracked tree; MEDIUM 4 — `ecosystem-scan` vs `repo-audit` duplicate trigger ownership plus contradictory retirement note; `openspec-explore/propose` use git-ignored `.sisyphus/plans/`; tracked root `keyword` carries unmarked CJK while C4 skips extensionless files; tracked `tests/build --package ex --example E301_switch_camera/` scratch artifacts; LOW 2 — `.agents/rules/README.md` omits communication/docker/tool-routing; PLAN §9.1 snapshot metrics stale. Resolution (D55, user-adjudicated): retired ecosystem-scan and 6 openspec-* skills (45->38); deleted `keyword` + tests stray; C4 scans all text files; added `tree-hygiene` + `inventory` legs; synced AGENTS/rules/PLAN; external P2 deferred to backlog. Dismissals: vendored `sk-xxxxxx` placeholder, `pixi.sh` shell-hook eval, relative MCP launcher path, `agent-model-tiers.md` reference, examples "21" CMakeLists count, opaque DEVSYS label.

## Open Items

- [ ] **T-H7 legacy-knob removal gate**: remove the three compat reads `PolyOrch_{RUST,NODE,PYTHON}_VSCODE_DEBUG` when zero grep hits and one minor cycle since landing.
- [ ] **D10.4 experiment residual**: prototype-tree absence; validation target bridge work is in the git-excluded plan zone (C6-scoped).
- [ ] **python face beta awaits corpus**: test/wheel/import verbs, uv/maturin, mixed python<->native debug.
- [ ] **Rust deferred register**: Windows/Android derive chains, emulator/THINLTO/OBJC/RC/ASM clusters, root `PolyOrchConfig.cmake` / package export chain (BLOCKED-ON-HOST); see decisions/history for full list.
- [ ] **O2**: remove or annotate the whitepaper's unsupported `xmake-idea`/DAP claim.
- [x] **O4**: closed 2026-11-04 by dual-track tool supply (Conan in dedicated Pixi env; vcpkg-tool via third-party face); see `history-archive.md:297-300`.
- [ ] **O5**: verify `xmake-vscode` project-local binary knob; pick D7's mechanism.
- [ ] **Review whitepaper unsupported claims** (Guild / CLion DAP assertion).
- [ ] **Next-generation PolyOrch (D56-D62)**: plan/architecture/design/whitepaper at `docs/plans/next-gen-orchestrator/`; Phase 0/1 implementation not started (new branch, direct replacement, no compat layer; D62 sets embedded QuickJS JS script stack, copy/link ops, Linux prerequisites).
- [x] **OpenSpec coverage**: six `openspec-*` skills removed under D55 (CLI absent; no OpenSpec adoption).

## History

Pre-2026-12-18 status detail (modules, verification logs, resolved items) is preserved verbatim in
`.agents/memorys/history-archive.md`. Decisions live in `.agents/memorys/decisions.md` +
`decisions/`; pitfalls in `.agents/memorys/pitfalls.md`; agent-system backlog in
`.agents/memorys/backlog.md`.
