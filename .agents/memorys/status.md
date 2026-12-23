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
| Target stack | Rust workspace CLI + closed static TOML (`polyorch.toml`), embedded Bellard QuickJS `2026-06-04` + `polyorch.fs`, single Rust `copy`/`link` registry + fd-relative fs layer, four extension faces + protocol v1.0, portable per-platform lock, core-computed provenance/artifacts, four versioned contracts; Linux x64 + Pixi v1; phases 0a/0b/1a/1b/2a-1/2a-2/2b/2c/3 |
| Current source tree | Branch `next`: workspace crates (`config/core/lock/script/adapters/providers/cli`), `vendor/quickjs/`, schemas/fixtures/golden, `scripts/ci/`, `bootstrap.sh`, v1.0 docs, Phase 1+2a-1+2a-2+2b + Phase 2c local scope + T3-0 metrics + D78 examples/self-host/executable TUI; old CMake line only on old line |
| Vendored deps | QuickJS `2026-06-04` (`vendor/quickjs/`, SHA-256 `b376e839...`, MIT); 58 Xmake agent skills retired under `docs/reference/xmake-skills/` (D31, C5-verified) |
| Language policy | English for all artifacts; Chinese only AI chat, `.omo/` plan docs, `README_zh.md` — C4 |
| Git | `main`; `feat/agent-governance-port`; replacement line branch `next` |

> Working-copy location is intentionally not stated here (C6); see D10 and git-excluded plan zone.

## Phase

**G2b passed locally 2026-12-22 (D75); Phase 2c local foundation/IDE landed (D76), platform runners deferred; D78 examples/self-host/executable TUI landed 2026-12-22.**
G0a/G0b/G1a/G1b/G2a1/G2a2/G2b passed locally: 46 test binaries pass,
`check.sh --strict` 38 legs, six lanes PASS; protocol v1.0 frozen (23 cases),
schemas 6/85 fixtures/7 JSON, diagnostics 122 codes; v0.1.0 not pushed/published.
T2B-1..7 language adapters (python/node/dotnet/gradle/flutter/swiftpm/colcon) and
T2B-9 TUI (upgraded by D78 to executable line-oriented thin frontend) landed with
real fixtures/contract tests; T2B-8 LuaRocks/Xrepo and T2B-10 release channels
explicitly deferred by LR7 user ruling (no demand records;
`docs/governance/lr7-deferrals.md`). Phase 2c local scope: target/task prerequisites,
host probe, ELF64 checks, exit 2/3 matrix, doctor diagnostics, artifact ELF
prerequisites/import validation, and T2C-4 read-only `polyorch ide <query>`; T2C-1
Linux arm64 and T2C-2/3 macOS/Windows runners deferred pending owner/cost (G2c
pending; `docs/governance/t2c-local-evidence.md`). T3-0 metrics basis landed (D77):
formula-version-1 opt-in export over archived events/provenance
(`tools/metrics/export.py`, `docs/derived/metrics.md`, `tests/fixtures/metrics/`);
no silent telemetry; T3-1..9 pending measured trigger + ruling
(`docs/governance/t3-0-evidence.md`). D78 added root dogfood `polyorch.toml`,
`examples/tutorial/` five-stack workspace (C/C++ CMake, Rust Cargo, C# dotnet,
Python uv, JS/TS pnpm), tutorial/docs, and `polyorch tui` target count/tree/describe
views plus gated streaming execution (`tui_exec.rs`) with sanitization, signal
reaping, secret-redaction and PTY tests; `./polyorch.sh cli|tui` front door with
static `-h` help and fail-fast binary lookup added (D79); D80 ruled full-screen
TUI; panel-hardened plan `docs/plans/d80-fullscreen-tui/PLAN.md` pending; further examples deferred.

## Modules (Target vs Current)

| Area | What |
|---|---|
| Target core modules | `polyorch-config` closed TOML schema v1; `polyorch-core` graph/planner/scheduler/fs/provenance/platform/ELF; `polyorch-script` embedded QuickJS runner/host API; `polyorch-adapters` CMake/Cargo/process + Phase 2b language adapters; `polyorch-providers` Pixi/conda/vcpkg/Conan/Docker-Podman/system; `polyorch-cli`/`polyorch-lock`; see `docs/modules/00-overview.md`, DESIGN §1/§12 |
| Current `next` tree | Workspace crates, `vendor/quickjs/`, schemas/fixtures/golden, `scripts/ci/`, `bootstrap.sh`, v1.0 docs, Phase 1+2a-1+2a-2+2b + Phase 2c local + D78 root `polyorch.toml`/`examples/tutorial/` |
| Old line | `cmake/PolyOrch*.cmake`, old `tests/`/`examples/` — old line only, maintenance-only 90 days after v0.1.0 (LR2); history in git/`history-archive.md` |
| Governance | `.agents/` rules/memory/skills/roles/teams, `scripts/agents/` (AgentsKit submodule + PolyOrch extension), `scripts/check.sh` 38-leg census |

## Verification

| Check | Command | Result |
|---|---|---|
| Workspace tests | `cargo test --workspace --locked` | 46 test binaries ok (2026-12-22; D78 implementation) |
| Governance gates | `bash scripts/check.sh --strict` | ok=38 skip=0 optional_skip=0 fail=0 (2026-12-22) |
| CI lanes | `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}` | all six PASS 2026-12-22 |
| Schema/diagnostics/docs | `validate-schemas.py`; `check-schema-golden.py`; `check-diagnostics.py`; `check-doc-examples.py`; `check-conventions.py` | 6 schemas/85 fixtures/7 JSON; 122 codes; doc examples/conventions PASS |
| QuickJS security | `bash scripts/ci/run-lane.sh security` | PASS (QuickJS/protocol/attestation checks; pinned clean-container system lane PASS) |
| Old-line baseline | `bash tests/run.sh` (old line only) | pass=84 fail=15 skip=50 (2026-12-18 host baseline; not `next` evidence) |

## Open Items

- [x] **AgentsKit license (T1B-1 release gate)**: same author, MIT confirmed 2026-12-22
  (D71); public distribution/archiving allowed; pack/template copies remain separate;
  `check-agentskit-boundary.py --release-gate` passes.
- [x] **G0a/G0b/G1a/G1b/G2a1/G2a2** passed locally (2026-12-21/22; D69-D74); evidence
  under `docs/governance/`; no remote push/public release/GitHub-hosted CI claim.
- [x] **Phase 2b / G2b passed 2026-12-22 (D75)**: T2B-1..7 adapters + T2B-9 TUI;
  review round 1 fixes in `272ea76`, round 2 no open Blocking; T2B-8/T2B-10 LR7
  deferrals recorded; evidence `docs/governance/g2b-evidence.md` + `g2b-review.md`.
- [x] **Phase 2c local scope (D76/D77)**: platform prerequisites/ELF/exit matrix,
  produced-artifact ELF import validation + T2C-4 IDE thin adapter; evidence
  `docs/governance/t2c-local-evidence.md`; G2c pending.
- [x] **T3-0 metrics basis (D77)**: formula v1 over archived events/provenance with
  schema-validated fixtures; no silent telemetry; evidence
  `docs/governance/t3-0-evidence.md`; G3 pending.
- [x] **Examples/TUI/self-hosting (D78, 2026-12-22)**: root dogfood `polyorch.toml`
  (`target:self`, non-hermetic system env), `examples/tutorial/` five-stack workspace
  with contract tests, tutorial/README updates, executable line-oriented TUI target
  view + gated streaming execution (`dry-run/CI/TERM/non-TTY`, 64 KiB line cap,
  sanitizer, signal/reap/fallback, PTY/secret tests); D80 ruled full-screen interactive
  TUI now (ratatui/crossterm, `--plain`/disabled fallback; plan pending);
  Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild,
  Colcon/ROS 2 public examples deferred; real native language toolchains absent
  (fake-tool boundary).
- [ ] **Deferred platform runners**: named CI runner ownership/cost for Linux arm64,
  macOS x64/arm64, Windows x64; T2C-1 runner evidence and T2C-2/T2C-3 pending.
- [ ] **Phase 3 candidates T3-1..9**: measured-trigger evidence + new rulings; not
  started (T3-0 basis only).
- [ ] **Operational follow-ups**: GitHub release credentials/protected environment
  setup (D71 backup policy); cutover date/migration guide; remote attestation UX/
  Docker-inner-jobserver follow-ups; benchmark threshold ruling; T1B-4 clean-container
  package-manager matrix; Node nested-root-lock importer assumption follow-up.

## History

Pre-2026-12-18 status detail is preserved in `history-archive.md`.
Decisions live in `.agents/memorys/decisions.md` + `decisions/`; pitfalls in
`.agents/memorys/pitfalls.md`; agent-system backlog in `.agents/memorys/backlog.md`.
