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
| Current source tree | Branch `next`: workspace crates (`config/core/lock/script/adapters/providers/cli`), `vendor/quickjs/`, schemas/fixtures/golden, `scripts/ci/`, `bootstrap.sh`, v1.0 docs, Phase 1-2b + Phase 2c local + T3-0 + D78-D82 examples/TUI/toolchain + D93 TUI hardening + D94 dependency toolchains; old CMake line only on old line |
| Vendored deps | QuickJS `2026-06-04` (`vendor/quickjs/`, SHA-256 `b376e839...`, MIT); direct `unicode-width 0.2` for TUI display-width wrapping; 58 Xmake agent skills retired under `docs/reference/xmake-skills/` (D31, C5-verified) |
| Language policy | English for all artifacts; Chinese only AI chat, `.omo/` plan docs, `README_zh.md` — C4 |
| Git | `main`; `feat/agent-governance-port`; replacement line branch `next` |

> Working-copy location is intentionally not stated here (C6); see D10 and git-excluded plan zone.

## Phase

**G2b passed locally 2026-12-22 (D75); Phase 2c local landed (D76), platform runners
deferred; D78-D82 examples/front-door/TUI/toolchain landed; D93 TUI hardening landed
locally 2026-12-24 (12 tasks/50 negative proofs, evidence
`docs/governance/tui-hardening-evidence.md`); outline indentation and
fail-closed CMake empty-pack fixes landed.** G0a-G2b passed locally:
`cargo test --workspace --locked` rc=0 (622 tests/50 groups), `check.sh --strict` 38 legs
on clean tree (local 37/38 with generated venv), six lanes PASS;
protocol v1.0 frozen (23 cases), schemas 6/86 fixtures/7 JSON, diagnostics 126 codes;
v0.1.0 unpublished. T2B-8/T2B-10 deferred by LR7; T3-0 metrics basis landed (D77), formula v2 landed (D84), trigger assessment
found no T3-1..8 trigger met (T3-1 needs real declared-input evidence), T3-9 ruled A
and landed (D85); T3-1..8 pending. D82 added pixi-backed defaults/locks, `--env` override,
clean provider activation, Node `package_manager`, doctor tool/C/C++ metadata, bundled
release pixi, and TUI env/deps/exec nodes. D94 dependency toolchain/tool bundle/Conan home/`deps install`/TUI landed locally 2026-12-25 (evidence `docs/governance/deps-toolchain-evidence.md`).

## Modules (Target vs Current)

| Area | What |
|---|---|
| Target core modules | `polyorch-config` closed TOML schema v1; `polyorch-core` graph/planner/scheduler/fs/provenance/platform/ELF; `polyorch-script` embedded QuickJS runner/host API; `polyorch-adapters` CMake/Cargo/process + Phase 2b language adapters; `polyorch-providers` Pixi/conda/vcpkg/Conan/Docker-Podman/system; `polyorch-cli`/`polyorch-lock`; see `docs/modules/00-overview.md`, DESIGN §1/§12 |
| Current `next` tree | Workspace crates, `vendor/quickjs/`, schemas/fixtures/golden, `scripts/ci/`, `bootstrap.sh`, v1.0 docs, Phase 1+2a-1+2a-2+2b + Phase 2c local + D78 root `polyorch.toml`/`examples/tutorial/` + D80-D82 TUI/config nodes + D82 pixi env/toolchain/release + D93 hardening (`tui_fullscreen.rs`) |
| Old line | `cmake/PolyOrch*.cmake`, old `tests/`/`examples/` — old line only, maintenance-only 90 days after v0.1.0 (LR2); history in git/`history-archive.md` |
| Governance | `.agents/` rules/memory/skills/roles/teams, `scripts/agents/` (AgentsKit submodule + PolyOrch extension), `scripts/check.sh` 38-leg census |

## Verification

| Check | Command | Result |
|---|---|---|
| Workspace tests | `cargo test --workspace --locked` | rc=0; 50 groups ok, 622 passed, 0 failed/ignored (2026-12-25; D94) |
| Governance gates | `bash scripts/check.sh --strict` | ok=38 clean tree; local 37/38 when generated `examples/*/.polyorch` triggers gate-i18n (2026-12-25) |
| CI lanes | `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}` | all six PASS 2026-12-25 |
| Schema/diagnostics/docs | `validate-schemas.py`; `check-schema-golden.py`; `check-diagnostics.py`; `check-doc-examples.py`; `check-conventions.py` | 6 schemas/86 fixtures/7 JSON; 126 codes; doc examples/conventions PASS |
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
- [x] **T3-0 metrics basis (D77/D84)**: formula v2 over archived events/provenance with
  command identity and non-null inputsDigest cache-repeat rules; no silent telemetry;
  evidence `docs/governance/t3-0-evidence.md`; trigger assessment
  `docs/governance/t3-trigger-assessment.md`.
- [x] **Examples/TUI/self-hosting (D78-D82)**: dogfood/tutorial pixi defaults and locks,
  `./polyorch.sh cli|tui`, full-screen/TUI config nodes + env/deps/exec details, release
  bundled pixi, D81/D82 negative proofs and evidence in `docs/governance/`; deferred
  platform runners and public Gradle/Flutter/SwiftPM/Colcon examples remain deferred.
- [x] **TUI hardening (D93) + follow-up fixes**: all 12 tasks/50 negative proofs landed
  locally (`tui-hardening-evidence.md`); outline indentation and CMake empty-pack
  fail-closed fixes landed; 5 review minors closed (2026-12-24).
- [ ] **Deferred platform runners**: named CI runner ownership/cost for Linux arm64,
  macOS x64/arm64, Windows x64; T2C-1 runner evidence and T2C-2/T2C-3 pending.
- [x] **T3-9 threshold policy (D85)**: refreshed baseline; same-context 1.5x median
  time/memory gate, context mismatch advisory; evidence `docs/governance/t3-9-evidence.md`.
- [ ] **Phase 3 T3-1..8**: trigger assessment (D83) found no trigger met; T3-1 needs
  real declared-input evidence; remaining require measured trigger + new ruling; G3 pending.
- [x] **Dependency toolchains (D94, 2026-12-25)**: Tasks 1-7 landed; config/toolchain
  switch, managed vcpkg, Conan home/profile, `deps install`, doctor, TUI actions, smoke,
  negative proofs (`deps-toolchain-evidence.md`).
- [x] **Roadmap follow-ups (2026-12-24)**: T1B-4 bootstrap matrix verified (36 checks);
  Node nested lock fallback fixed; vcpkg/Conan prefixes + real CMake smoke landed;
  Phase 3 trigger refresh still shows no T3-1..8 trigger.
- [ ] **Operational follow-ups**: GitHub release credentials/protected environment setup
  (D71 backup policy); exact v0.1.0 cutover date (`migration.md` exists); real remote
  attestation verification and Make 4.4/Ninja inner jobserver child semantics.

## History

Pre-2026-12-18 status detail is preserved in `history-archive.md`.
Decisions live in `.agents/memorys/decisions.md` + `decisions/`; pitfalls in
`.agents/memorys/pitfalls.md`; agent-system backlog in `.agents/memorys/backlog.md`.
