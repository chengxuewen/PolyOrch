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
| Target stack | Rust workspace CLI + closed static TOML (`polyorch.toml`), embedded official Bellard QuickJS `2026-06-04` + minimal `polyorch.fs`, single Rust `copy`/`link` registry + fd-relative fs layer, four extension faces + protocol v1.0, portable per-platform lock, core-computed provenance/artifacts, four versioned machine contracts; Linux x64 + Pixi v1; phases 0a/0b/1a/1b/2a-1/2a-2/2b/2c/3 |
| Current source tree | Branch `next`: Rust workspace crates (`config/core/lock/script/adapters/providers/cli`), `vendor/quickjs/`, schemas/fixtures/golden, `scripts/ci/` lanes/validators, `bootstrap.sh`, v1.0 docs, Phase 1+2a-1+2a-2+2b + Phase 2c local foundation/IDE/artifact ELF import validation + T3-0 metrics basis implemented; old CMake line only on old line |
| Vendored deps | QuickJS `2026-06-04` (`vendor/quickjs/`, SHA-256 `b376e839...`, MIT); 58 Xmake agent skills retired under `docs/reference/xmake-skills/` (D31, C5-verified) |
| Language policy | English for all artifacts; Chinese only AI chat, `.omo/` plan docs, `README_zh.md` — C4 |
| Git | `main`; `feat/agent-governance-port`; replacement line branch `next` |

> Working-copy location is intentionally not stated here (C6); see D10 and git-excluded plan zone.

## Phase

**G2b passed locally 2026-12-22 (D75); Phase 2c local foundation/IDE landed (D76), platform runners deferred.**
G0a/G0b/G1a/G1b/G2a1/G2a2/G2b passed locally: 42 test binaries pass,
`check.sh --strict` 38 legs, six lanes PASS; protocol v1.0 frozen (23 cases),
schemas 6/85 fixtures/7 JSON, diagnostics 122 codes; v0.1.0 not pushed/published.
T2B-1..7 language adapters (python/node/dotnet/gradle/flutter/swiftpm/colcon) and
T2B-9 read-only TUI landed with real fixtures/contract tests; T2B-8 LuaRocks/Xrepo
and T2B-10 release channels explicitly deferred by LR7 user ruling (no demand
records; `docs/governance/lr7-deferrals.md`).
Phase 2c local scope: optional target/task prerequisites, host probe, ELF64
verneed/verdef/machine checks, pre-execution exit 2/3 matrix, doctor diagnostics,
produced-artifact ELF `prerequisites` derivation + import validation, and T2C-4
read-only `polyorch ide <query>` thin CLI/JSON adapter; T2C-1 Linux arm64 runner and
T2C-2/3 macOS/Windows runner tasks deferred pending named owner/cost (G2c pending;
`docs/governance/t2c-local-evidence.md`). T3-0 measurement/export basis landed
(D77): formula-version-1 opt-in metrics over archived `events.ndjson`/`provenance.json`
(`tools/metrics/export.py`, `docs/derived/metrics.md`, `tests/fixtures/metrics/`,
validated by `scripts/ci/validate-workspace-fixtures.py`); no silent telemetry;
T3-1..9 pending measured trigger + new ruling (`docs/governance/t3-0-evidence.md`).

## Modules (Target vs Current)

| Area | What |
|---|---|
| Target core modules | `polyorch-config` closed TOML schema v1; `polyorch-core` graph/planner/scheduler/fs/provenance/platform/ELF; `polyorch-script` embedded QuickJS runner/host API; `polyorch-adapters` CMake/Cargo/process + Phase 2b language adapters; `polyorch-providers` Pixi/conda/vcpkg/Conan/Docker-Podman/system; `polyorch-cli`/`polyorch-lock`; see `docs/modules/00-overview.md`, DESIGN §1/§12 |
| Current `next` tree | Workspace crates (`polyorch-config/core/lock/script/adapters/providers/cli`), `vendor/quickjs/`, schemas/fixtures/golden, `scripts/ci/` lanes/validators, `bootstrap.sh`, v1.0 docs, Phase 1+2a-1+2a-2+2b implementation + Phase 2c local scope |
| Old line | `cmake/PolyOrch*.cmake`, old `tests/`/`examples/` — old line only, maintenance-only for 90 days after v0.1.0 (LR2); history in git/`history-archive.md` |
| Governance | `.agents/` rules/memory/skills/roles/teams, `scripts/agents/` (AgentsKit submodule + PolyOrch extension), `scripts/check.sh` 38-leg census |

## Verification

| Check | Command | Result |
|---|---|---|
| Workspace tests | `cargo test --workspace --locked` | 42 test binaries ok (2026-12-22; `next` @ `272ea76`) |
| Governance gates | `bash scripts/check.sh --strict` | ok=38 skip=0 optional_skip=0 fail=0 (2026-12-22) |
| CI lanes | `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}` | all six PASS 2026-12-22 |
| Schema/diagnostics/docs | `validate-schemas.py`; `check-schema-golden.py`; `check-diagnostics.py`; `check-doc-examples.py`; `check-conventions.py` | 6 schemas/85 fixtures/7 JSON; 122 codes; doc examples/conventions PASS |
| QuickJS security | `bash scripts/ci/run-lane.sh security` | PASS (QuickJS/protocol/attestation checks; pinned clean container system lane PASS) |
| Old-line baseline | `bash tests/run.sh` (old line only) | pass=84 fail=15 skip=50 (2026-12-18 host baseline; not `next` evidence) |

## Open Items

- [x] **AgentsKit license (T1B-1 release gate)**: same author, MIT confirmed 2026-12-22
  (D71); public distribution/archiving allowed; pack/template copies remain a separate
  ruling; `check-agentskit-boundary.py --release-gate` passes.
- [x] **G0a/G0b/G1a/G1b/G2a1/G2a2** passed locally (2026-12-21/22; D69-D74); evidence
  and review records under `docs/governance/`; no remote push/public release/GitHub-
  hosted CI claim.
- [x] **Phase 2b / G2b passed 2026-12-22 (D75)**: T2B-1..7 language adapters, T2B-9
  TUI, fresh review round 1 3 Blocking fixed in `272ea76`, round 2 no open Blocking;
  T2B-8/T2B-10 explicit LR7 deferral rulings recorded; evidence
  `docs/governance/g2b-evidence.md` + `g2b-review.md` + `lr7-deferrals.md`.
- [x] **Phase 2c local scope 2026-12-22 (D76/D77)**: platform prerequisites/ELF/exit
  matrix, produced-artifact ELF import validation + T2C-4 IDE thin adapter landed;
  evidence `docs/governance/t2c-local-evidence.md`; G2c remains pending.
- [x] **T3-0 measurement/export basis 2026-12-22 (D77)**: formula version 1 over
  archived events/provenance ledgers with schema-validated fixtures; no silent
  telemetry; evidence `docs/governance/t3-0-evidence.md`; G3 remains pending.
- [ ] **Deferred platform runners**: named CI runner ownership/cost for Linux arm64,
  macOS x64/arm64, Windows x64; T2C-1 runner evidence and T2C-2/T2C-3 pending.
- [ ] **Phase 3 candidates T3-1..9**: measured-trigger evidence + new user rulings; not
  started (T3-0 basis only).
- [ ] **Examples/TUI/self-hosting (D78, user-adjudicated 2026-12-22)**: dual-track
  repo-root dogfood config + public multi-language example workspace; executable thin
  TUI reusing CLI engine; core five stacks first (C/C++ CMake, Rust Cargo, C# dotnet,
  Python uv, JS/TS pnpm), Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild,
  Colcon/ROS 2 public examples later; implementation brief/confirmation pending.
- [ ] **Operational follow-ups**: GitHub release credentials/protected environment setup
  (solo-maintainer backup policy D71); exact v0.1.0 cutoff date/migration guide; real
  remote attestation UX/Docker-inner-jobserver follow-ups; benchmark baseline/threshold
  ruling; T1B-4 clean-container package-manager matrix; Node nested-root-lock importer
  assumption follow-up.

## History

Pre-2026-12-18 status detail is preserved unconditionally in `history-archive.md`.
Decisions live in `.agents/memorys/decisions.md` + `decisions/`; pitfalls in
`.agents/memorys/pitfalls.md`; agent-system backlog in `.agents/memorys/backlog.md`.
