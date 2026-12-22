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
| Target stack | Rust workspace CLI + closed static TOML (`polyorch.toml`), embedded official Bellard QuickJS `2026-06-04` + minimal `polyorch.fs`, single Rust `copy`/`link` registry + fd-relative fs layer, four extension faces + Phase 2a-1 four-face JSON-RPC plugin protocol, portable per-platform lock, core-computed provenance/artifacts, four versioned machine contracts; Linux x64 + Pixi v1; phases 0a/0b/1a/1b/2a-1/2a-2/2b/2c/3 (D56-D65) |
| Current source tree | Branch `next`: Rust workspace skeleton (`crates/`), vendored `vendor/quickjs/`, draft `schemas/` + fixtures, new CI lanes/validators (`scripts/ci/`), D65 `bootstrap.sh`; old CMake product tree lives only on the old line |
| Vendored deps | QuickJS `2026-06-04` (`vendor/quickjs/`, SHA-256 `b376e839...`, MIT); 58 Xmake agent skills retired under `docs/reference/xmake-skills/` (D31, C5-verified) |
| Language policy | English for all artifacts; Chinese only AI chat, `.omo/` plan docs, `README_zh.md` — C4 |
| Git | `main`; `feat/agent-governance-port`; replacement line branch `next` |

> Working-copy location is intentionally not stated here (C6); see D10 and git-excluded plan zone.

## Phase

**G2a2 passed locally 2026-12-22 (D74); Phase 2b next.**
Phase 1a+1b+2a-1+2a-2 complete locally: 37 test binaries pass, `check.sh --strict` 38
legs, six lanes PASS; protocol v1.0 frozen (23 fixture cases), vcpkg/Conan/conda/Docker-
Podman/tool-store/parallel `--jobs`+`--keep-going`/attestations/SARIF+JUnit/MCP/migrate
landed with fresh-context review closure; v0.1.0 not pushed/published. Next: Phase 2b
language adapters/TUI/demand-backed channels (G2b per capability).
T0B-1 schema golden + 54 exact expected errors (83 fixtures now); T0B-2 diagnostics/CLI/
contract version freeze + generated docs; T0B-3 four-face JSON-RPC fixture skeleton
(final protocol freeze G2a1); T0B-4 workspace-min + negative corpus + benchmark schema.
Next: Phase 1a T1A-1..T1A-11 (core vertical slice). Gate count 38 legs.
T0A-1 cut over branch/old-tree/gates; T0A-2 workspace/toolchain; T0A-3 bootstrap; T0A-4
QuickJS vendor/build/security lane; T0A-5 DESIGN §12 contracts + draft seven schema/
registry files + 64 fixtures at G0a; schema corpus now 83 fixtures; T0A-6 docs cleanup; T0A-7 CI lanes/validators/pins/
benchmark scaffold; T0A-8 carrier checks + user ruling (2026-12-21): no push, local
AgentsKit commits carried by approved local carry policy; user adjudication 2026-12-22
(D71): same author, MIT license, public distribution/archiving allowed (pack/template
copies remain a separate ruling).

## Modules (Target vs Current)

| Area | What |
|---|---|
| Target core modules | `polyorch-config` closed TOML schema v1; `polyorch-core` graph/planner/scheduler/fs/provenance; `polyorch-script` embedded QuickJS runner/host API; `polyorch-adapters` (CMake/Cargo/process); `polyorch-providers` (Pixi/system); `polyorch-cli`/`polyorch-lock`; see `docs/modules/00-overview.md`, DESIGN §1/§12 |
| Current `next` tree | Workspace crates (`polyorch-config/core/lock/script/adapters/providers/cli`), `vendor/quickjs/`, schemas/fixtures/golden, `scripts/ci/` lanes/validators, `bootstrap.sh`, v1.0 docs, Phase 1+2a-1+2a-2 implementation on `next` |
| Old line | `cmake/PolyOrch*.cmake`, old `tests/`/`examples/` — old line only, maintenance-only for 90 days after v0.1.0 (LR2); history in git/`history-archive.md` |
| Governance | `.agents/` rules/memory/skills/roles/teams, `scripts/agents/` (AgentsKit submodule + PolyOrch extension), `scripts/check.sh` 33-leg census |

## Verification

| Check | Command | Result |
|---|---|---|
| Governance gates | `bash scripts/check.sh --strict` | ok=38 skip=0 optional_skip=0 fail=0 (2026-12-22; `next`) |
| CI lanes | `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}` | all six PASS 2026-12-22 |
| Bootstrap | `bash scripts/ci/test-bootstrap.sh`; `bash scripts/ci/clean-container-smoke.sh` | 75 checks/0 failures; pinned-image clean-rootfs smoke PASS (~3 min) |
| QuickJS security | `bash scripts/ci/run-lane.sh security` | PASS (check-quickjs, sanitizer/fuzz 2 s PR default, escalation self-test, CVE drill) |
| Schemas/docs drafts | `python3 scripts/ci/validate-schemas.py`; `python3 scripts/ci/check-doc-examples.py` | 6 schema files, 83 fixtures, 7 JSON files ok; doc TOML examples validate |
| Old-line baseline | `bash tests/run.sh` (old line only) | pass=84 fail=15 skip=50 (2026-12-18 host baseline; not `next` evidence) |

## Open Items

- [x] **AgentsKit license (T1B-1 release gate)**: same author, MIT confirmed 2026-12-22
  (D71); public distribution/archiving allowed; pack/template copies remain a separate
  ruling; `check-agentskit-boundary.py --release-gate` passes.
- [x] **Phase 0b (G0b) passed 2026-12-22**: schema/registry freeze, diagnostics/CLI/
  contract tables, four-face protocol skeleton, workspace/benchmark fixtures; evidence
  in §14.4 + docs/governance/g0b-evidence.md.
- [x] **G0a passed 2026-12-21**: panel round-1 findings remediated; round-2 re-review no
  open Blocking; §14.4 record + docs/governance/g0a-review.md; local lanes evidence
  (no remote CI-green claim under local-only AgentsKit pin).
- [x] **G1b passed 2026-12-22 (D72)**: T1B-1..T1B-4 implementation + review/evidence;
  no remote push/public v0.1.0 publish; GitHub-hosted CI not claimed.
- [x] **Phase 1a / G1a passed 2026-12-22 (D69)**: vertical slice + CLI + 24 test binaries;
  review evidence in docs/governance/g1a-evidence.md.
- [x] **Phase 2a-1 / G2a1 passed 2026-12-22 (D73)**: protocol v1.0 frozen,
  four-face fixtures + core/CLI plugin tests, lock/local-state digest/trust/plan/release
  guard; evidence in docs/governance/g2a1-evidence.md + g2a1-review.md.
- [x] **Phase 2a-2 / G2a2 passed 2026-12-22 (D74)**: providers/exec/tool-store/parallel
  scheduler/attestations/exporters/MCP/migrate; evidence in
  docs/governance/g2a2-evidence.md + g2a2-review.md.
- [ ] **Phase 2b/2c**: language adapters/TUI/on-demand Xrepo/channels; platforms/IDE.
  **Phase 3**: measured-trigger candidates only with new rulings.
- [ ] **Operational follow-ups**: GitHub release credentials/protected environment setup (solo-maintainer backup policy D71);
  exact v0.1.0 cutoff date/migration guide; real remote attestation UX/Docker-inner-jobserver
  follow-ups; per-platform CI owner/cost; benchmark baseline/threshold ruling; T1B-4
  clean-container package-manager matrix.

## History

Pre-2026-12-18 status detail is preserved unconditionally in `history-archive.md`.
Decisions live in `.agents/memorys/decisions.md` + `decisions/`; pitfalls in
`.agents/memorys/pitfalls.md`; agent-system backlog in `.agents/memorys/backlog.md`.
