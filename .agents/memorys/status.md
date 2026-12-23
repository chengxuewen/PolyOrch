# PolyOrch — Status

> Resident digest (<8,000 bytes). Present state first; detail lives in
> `history-archive.md`, `decisions.md` (+ `decisions/`), `pitfalls.md`, and `backlog.md`.

## Project

| Field | Value |
|---|---|
| Name | PolyOrch (`DEVSYS/PolyOrch`) |
| Domain | Polyglot monorepo build orchestration |
| Brand / CLI / acronym | `PolyOrch` / `polyorch` / **PBOS** |
| Target stack | Rust workspace CLI + closed static TOML (`polyorch.toml`), embedded Bellard QuickJS `2026-06-04` + `polyorch.fs`, single Rust `copy`/`link` registry + fd-relative fs layer, four extension faces + protocol v1.0, portable per-platform lock, core-computed provenance/artifacts, four versioned contracts; Linux x64 + Pixi v1; phases 0a/0b/1a/1b/2a-1/2a-2/2b/2c/3 |
| Current source tree | Branch `next`: workspace crates (`config/core/lock/script/adapters/providers/cli`), `vendor/quickjs/`, schemas/fixtures/golden, `scripts/ci/`, `bootstrap.sh`, v1.0 docs, Phase 1+2a-1+2a-2+2b + Phase 2c local + T3-0 metrics + D78 examples/self-host/TUI + D79 front door + D80 full-screen TUI + D81 mouse/Workspace Outline/Action Palette; old CMake line only on old line |
| Vendored deps | QuickJS `2026-06-04` (`vendor/quickjs/`, SHA-256 `b376e839...`, MIT); direct `unicode-width 0.2` for TUI display-width wrapping; 58 Xmake agent skills retired under `docs/reference/xmake-skills/` (D31, C5-verified) |
| Language policy | English for all artifacts; Chinese only AI chat, `.omo/` plan docs, `README_zh.md` — C4 |
| Git | `main`; `feat/agent-governance-port`; replacement line branch `next` |

> Working-copy location is intentionally not stated here (C6); see D10 and git-excluded plan zone.

## Phase

**G2b passed locally 2026-12-22 (D75); Phase 2c local foundation/IDE landed (D76), platform
runners deferred; D78 examples/self-host/TUI, D79 front door, D80 full-screen TUI, and
D81 TUI usability landed 2026-12-22/23.** G0a/G0b/G1a/G1b/G2a1/G2a2/G2b passed locally:
`cargo test --workspace --locked` rc=0 (46 result groups, 389 tests, 46 test targets);
`check.sh --strict` 38 legs, six lanes PASS; protocol v1.0 frozen (23 cases), schemas
6/85 fixtures/7 JSON, diagnostics 122 codes; v0.1.0 not pushed/published.
T2B-1..7 adapters + T2B-9 TUI landed; T2B-8 LuaRocks/Xrepo and T2B-10 release
channels deferred by LR7 (`docs/governance/lr7-deferrals.md`). Phase 2c local:
prerequisites/ELF/exit matrix/artifact import/T2C-4 IDE; platform runners deferred
(G2c pending; `docs/governance/t2c-local-evidence.md`). T3-0 metrics basis landed (D77:
opt-in formula v1 export; no silent telemetry; evidence `docs/governance/t3-0-evidence.md`);
T3-1..9 pending trigger/ruling. D78 added root dogfood `polyorch.toml`,
`examples/tutorial/` five-stack workspace, tutorial/docs, and line/streaming TUI;
D79 added `./polyorch.sh cli|tui`; D80 upgraded TTY+enabled default to full-screen
`ratatui 0.29`/`crossterm 0.28.1` UI (`--plain` fallback, keyboard/cancel/restore,
bounded logs, single signal owner, A1-A13 evidence in `docs/governance/d80-tui-evidence.md`);
D81 added mouse/SGR capture + keyboard fallback, `--no-mouse`/`--no-color`/`NO_COLOR`,
responsive layouts/styles, scrollbar drag/track click, unified Workspace Outline
(Targets+Tasks, Needs/Used by, lazy describe, task `r`), log wrap/follow cache, details
scroll, SIGSTOP suspend, filter/help/refresh, Action Palette (clean confirm, no quit),
55 negative proofs, B1-B9 evidence in `docs/governance/d81-tui-evidence.md` (index
`docs/plans/README.md`). Further examples deferred.

## Modules (Target vs Current)

| Area | What |
|---|---|
| Target core modules | `polyorch-config` closed TOML schema v1; `polyorch-core` graph/planner/scheduler/fs/provenance/platform/ELF; `polyorch-script` embedded QuickJS runner/host API; `polyorch-adapters` CMake/Cargo/process + Phase 2b language adapters; `polyorch-providers` Pixi/conda/vcpkg/Conan/Docker-Podman/system; `polyorch-cli`/`polyorch-lock`; see `docs/modules/00-overview.md`, DESIGN §1/§12 |
| Current `next` tree | Workspace crates, `vendor/quickjs/`, schemas/fixtures/golden, `scripts/ci/`, `bootstrap.sh`, v1.0 docs, Phase 1+2a-1+2a-2+2b + Phase 2c local + D78 root `polyorch.toml`/`examples/tutorial/` + D80 full-screen TUI + D81 unified Workspace Outline/mouse/palette (`tui_fullscreen.rs`) |
| Old line | `cmake/PolyOrch*.cmake`, old `tests/`/`examples/` — old line only, maintenance-only 90 days after v0.1.0 (LR2); history in git/`history-archive.md` |
| Governance | `.agents/` rules/memory/skills/roles/teams, `scripts/agents/` (AgentsKit submodule + PolyOrch extension), `scripts/check.sh` 38-leg census |

## Verification

| Check | Command | Result |
|---|---|---|
| Workspace tests | `cargo test --workspace --locked` | rc=0; 46 result groups ok, 389 passed, 0 failed/ignored, 46 targets (2026-12-23; D81) |
| Governance gates | `bash scripts/check.sh --strict` | ok=38 skip=0 optional_skip=0 fail=0 (2026-12-23; D81) |
| CI lanes | `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}` | all six PASS 2026-12-23 (D81) |
| Schema/diagnostics/docs | `validate-schemas.py`; `check-schema-golden.py`; `check-diagnostics.py`; `check-doc-examples.py`; `check-conventions.py` | 6 schemas/85 fixtures/7 JSON; 122 codes; doc examples/conventions PASS |
| QuickJS security | `bash scripts/ci/run-lane.sh security` | PASS (QuickJS/protocol/attestation checks; pinned clean-container system lane PASS) |
| Old-line baseline | `bash tests/run.sh` (old line only) | pass=84 fail=15 skip=50 (2026-12-18 host baseline; not `next` evidence) |

## Open Items

- [x] **AgentsKit license (T1B-1 release gate)**: same author, MIT confirmed 2026-12-22
  (D71); public distribution/archiving allowed; `check-agentskit-boundary.py --release-gate` passes.
- [x] **G0a/G0b/G1a/G1b/G2a1/G2a2** passed locally (D69-D74); evidence under
  `docs/governance/`; no remote push/public release/GitHub-hosted CI claim.
- [x] **Phase 2b / G2b passed 2026-12-22 (D75)**: T2B-1..7 adapters + T2B-9 TUI; review
  fixes in `272ea76`, round 2 no open Blocking; LR7 deferrals recorded; evidence
  `docs/governance/g2b-evidence.md` + `g2b-review.md`.
- [x] **Phase 2c local scope (D76/D77)**: prerequisites/ELF/exit matrix, artifact ELF
  import + T2C-4 IDE adapter; evidence `docs/governance/t2c-local-evidence.md`; G2c pending.
- [x] **T3-0 metrics basis (D77)**: formula v1 over archived events/provenance; no silent
  telemetry; evidence `docs/governance/t3-0-evidence.md`; G3 pending.
- [x] **Examples/TUI/self-hosting (D78/D79/D80/D81)**: dogfood config, `examples/tutorial/`,
  `./polyorch.sh cli|tui`, full-screen TUI with A1-A13, and D81 Workspace Outline/mouse/
  scrollbar/Action Palette B1-B9 + 55 negative proofs; evidence in `docs/governance/`;
  Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild, Colcon/ROS 2 public examples deferred;
  real native language toolchains absent (fake-tool boundary).
- [ ] **Deferred platform runners**: named CI runner ownership/cost for Linux arm64,
  macOS x64/arm64, Windows x64; T2C-1 runner evidence and T2C-2/T2C-3 pending.
- [ ] **Phase 3 candidates T3-1..9**: measured-trigger evidence + new rulings; not started.
- [ ] **Operational follow-ups**: GitHub release credentials/protected environment setup
  (D71 backup policy); cutover date/migration guide; remote attestation UX/Docker-inner-
  jobserver follow-ups; benchmark threshold ruling; T1B-4 clean-container package-manager
  matrix; Node nested-root-lock importer assumption follow-up.

## History

Pre-2026-12-18 status detail is preserved in `history-archive.md`.
Decisions live in `.agents/memorys/decisions.md` + `decisions/`; pitfalls in
`.agents/memorys/pitfalls.md`; agent-system backlog in `.agents/memorys/backlog.md`.
