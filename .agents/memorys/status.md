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
| Current source tree | Branch `next`: workspace crates, `vendor/quickjs/`, schemas/fixtures/golden, `scripts/ci/`, `bootstrap.sh`, v1.0 docs, phases 1-2c local + D78-D100 docs/plans/examples; old CMake line only on old line |
| Vendored deps | QuickJS `2026-06-04` (`vendor/quickjs/`, SHA-256 `b376e839...`, MIT); 58 Xmake agent skills retired under `docs/reference/xmake-skills/` (D31, C5-verified) |
| Language policy | English for all artifacts; Chinese only AI chat, `.omo/` plan docs, `README_zh.md` — C4 |
| Git | `main`; `feat/agent-governance-port`; replacement line branch `next` |

> Working-copy location is intentionally not stated here (C6); see D10 and git-excluded plan zone.

## Phase

**G2b local 2026-12-22; Phase 2c local; D78-D103 TUI/toolchain/state/install/bindings/parallel/memory governance; D104 local device lifecycle P1-P3 + TUI slices A-C + hardening (real-device lane locally BLOCKED); AgentsKit absorption P1-P5 implemented locally 2026-12-31 (D106; evidence docs/governance/agentskit-absorption-evidence.md; upstream local carry pin b8826d1, 11 commits not pushed).** G0a-G2b passed locally: `cargo test --workspace --locked` rc=0, `check.sh --strict` 38 legs; protocol v1.0 frozen; schemas 6/91 fixtures/7 JSON, diagnostics 176 codes; v0.1.0 unpublished. T2B-8/T2B-10 deferred (LR7); T3-1..8 pending.

## Modules (Target vs Current)

| Area | What |
|---|---|
| Target core modules | `polyorch-config` closed TOML schema v1; `polyorch-core` graph/planner/scheduler/fs/provenance/platform/ELF; `polyorch-script` embedded QuickJS runner/host API; `polyorch-adapters` CMake/Cargo/process + Phase 2b language adapters; `polyorch-providers` Pixi/conda/vcpkg/Conan/Docker-Podman/system; `polyorch-cli`/`polyorch-lock`; see `docs/modules/00-overview.md`, DESIGN §1/§12 |
| Current `next` tree | Workspace crates, `vendor/quickjs/`, schemas/fixtures/golden, `scripts/ci/`, `bootstrap.sh`, v1.0 docs, Phase 1+2a-1+2a-2+2b + Phase 2c local + D78 examples/tutorial + D80-D82 TUI/config nodes + D93 hardening + D99 install lifecycle + D100 bindings follow-up + D104 device CLI/providers/TUI/schema fixtures |
| Old line | `cmake/PolyOrch*.cmake`, old `tests/`/`examples/` — old line only, maintenance-only 90 days after v0.1.0 (LR2); history in git/`history-archive.md` |
| Governance | `.agents/` rules/memory/skills/roles/teams, `scripts/agents/` (thin forwarding/guard + host data/policy; AgentsKit submodule), `scripts/check.sh` 38-leg census |

## Verification

| Check | Command | Result |
|---|---|---|
| Workspace tests | `cargo test --workspace --locked` | rc=0 (2026-12-31; P5-6) |
| Governance gates | `bash scripts/check.sh --strict` | ok=38 skip=0 fail=0 (2026-12-31; P5-6) |
| Bindings real smoke | `bash scripts/ci/test-examples-real.sh bindings` | 136 PASS / 0 FAIL / 0 BLOCKED (2026-12-29; D100) |
| Schema/diagnostics/docs | schema/golden/diagnostics/doc-example scripts via `check.sh` | 6 schemas/91 fixtures/7 JSON; 176 codes; PASS |
| Device coverage | device CLI/PTY/schema tests; `scripts/ci/test-device-real.sh` | fake-tool + PTY PASS; real lane BLOCKED (no adb/xcrun) |
| QuickJS security | `bash scripts/ci/run-lane.sh security` | PASS (QuickJS/protocol/attestation checks; pinned clean-container system lane PASS) |

## Open Items

- [x] **AgentsKit license (T1B-1 release gate)**: same author, MIT confirmed 2026-12-22 (D71); public distribution/archiving allowed; pin `bff8b60` rebased on upstream `649aecc` and pushed 2026-12-29 (fetchable); `check-agentskit-boundary.py --release-gate` passes.
- [x] **G0a-G2a2** passed locally (D69-D74); evidence under `docs/governance/`; no remote push/release/CI claim.
- [x] **G2b passed 2026-12-22 (D75)**: T2B-1..7 adapters + T2B-9 TUI; LR7 deferrals; evidence `docs/governance/g2b-evidence.md` + `g2b-review.md`.
- [x] **Phase 2c local scope (D76/D77)**: prerequisites/ELF/exit matrix, artifact ELF import + T2C-4 IDE adapter; evidence `docs/governance/t2c-local-evidence.md`; G2c pending.
- [x] **T3-0 metrics basis (D77/D84)**: formula v2 over archived events/provenance with command identity and non-null inputsDigest cache-repeat rules; no silent telemetry; evidence `docs/governance/t3-0-evidence.md`; trigger assessment `docs/governance/t3-trigger-assessment.md`.
- [x] **Examples/TUI/self-hosting (D78-D82)**: dogfood/tutorial pixi locks, `./polyorch.sh cli|tui`, config nodes, bundled pixi; evidence in `docs/governance/`.
- [x] **TUI hardening (D93)**: 12 tasks/50 negative proofs; evidence `tui-hardening-evidence.md`.
- [x] **D96 local-state architecture (2026-12-25)**: 8/8 A; markers/recovery/confinement/doctor checks; evidence `docs/governance/local-state-architecture-evidence.md`.
- [x] **D97 target-action remediation + TUI state + Phase F**: safe-fs/actions/TUI/deploy/clean/JS guards; N22-N26 red/green; evidence `docs/governance/target-actions-evidence.md`.
- [x] **D98 logging + F1/F2**: severity/timestamps/links, edit-gate, live streaming; N28-N49 red/green; evidence `docs/governance/logging-contract-evidence.md`.
- [x] **D99 install lifecycle + dependencies example**: managed ledger/transaction, replace-required diagnostic, CLI/TUI confirm + `--replace`, doctor; `examples/dependencies/` default pixi + smoke/goldens; N50-N60 red/green; evidence `docs/governance/install-lifecycle-evidence.md`.
- [x] **D100 bindings example post-H1 dist-structure rulings (2026-12-29, local)**: 12/12; lean/core staging, SDK CMake/pkg-config/SONAME/`$ORIGIN`, leak scans, `clean-staging-root` + TUI/modal, install metadata, per-ecosystem release builder/metadata; N84-N109 red/green; evidence `docs/governance/bindings-example-evidence.md`.
- [x] **Roadmap follow-ups (2026-12-24)**: T1B-4 bootstrap matrix (36 checks); Node nested lock fix; vcpkg/Conan prefixes + CMake smoke; no T3-1..8 trigger.
- [x] **T3-9 threshold policy (D85)**: refreshed baseline; same-context 1.5x median time/memory gate, context mismatch advisory; evidence `docs/governance/t3-9-evidence.md`.
- [ ] **Deferred platform runners**: named CI runner ownership/cost for Linux arm64, macOS x64/arm64, Windows x64; T2C-1 runner evidence and T2C-2/T2C-3 pending.
- [ ] **Phase 3 T3-1..8**: trigger assessment (D83) found no trigger met; T3-1 needs real declared-input evidence; remaining require measured trigger + new ruling; G3 pending.
- [ ] **Operational follow-ups**: GitHub release credentials/protected environment setup (D71 backup policy); exact v0.1.0 cutover date (`migration.md` exists); real remote attestation verification and Make 4.4/Ninja inner jobserver child semantics.
- [x] **AgentsKit absorption P1-P5 (2026-12-31)**: local complete; evidence `docs/governance/agentskit-absorption-evidence.md`; upstream 11 local commits not pushed (pin `b8826d1` carry).
- [ ] **Device lifecycle real-host follow-ups (D104)**: run opt-in `scripts/ci/test-device-real.sh` on hosts with `adb`/`emulator`/`xcrun`; add device provenance raw identity/state transitions; residual P1-P3 contract hardening/tests.

## History

Pre-2026-12-18 status detail is preserved in `history-archive.md`.
Decisions live in `.agents/memorys/decisions.md` + `decisions/`; pitfalls in `.agents/memorys/pitfalls.md`; agent-system backlog in `.agents/memorys/backlog.md`.
