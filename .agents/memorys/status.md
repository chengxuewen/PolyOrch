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

**Phase 0a foundation landed on `next` (T0A-1..T0A-7); T0A-8 blocked on user ruling.**
T0A-1 cut over branch/old-tree/gates; T0A-2 workspace/toolchain; T0A-3 bootstrap; T0A-4
QuickJS vendor/build/security lane; T0A-5 DESIGN §12 contracts + draft seven schema/
registry files + 46 fixtures; T0A-6 docs cleanup; T0A-7 CI lanes/validators/pins/
benchmark scaffold. T0A-8 carrier checks pass, but AgentsKit license (`UNLICENSED`) and
unpushed local upstream commits `a27213d`/`8002e14` (pin `8002e14` not on `origin/main`)
need an explicit user decision (push or approved carry policy; license confirmation);
release/public distribution/archiving/pack copies stay blocked. Next: close G0a after
user ruling + fresh-context panel review, then Phase 0b freeze (T0B-1..T0B-4).

## Modules (Target vs Current)

| Area | What |
|---|---|
| Target core modules | `polyorch-config` closed TOML schema v1; `polyorch-core` graph/planner/scheduler/fs/provenance; `polyorch-script` embedded QuickJS runner/host API; `polyorch-adapters` (CMake/Cargo/process); `polyorch-providers` (Pixi/system); `polyorch-cli`/`polyorch-lock`; see `docs/modules/00-overview.md`, DESIGN §1/§12 |
| Current `next` tree | Workspace crates (skeleton + `polyorch-script` QuickJS shim/4 tests), `vendor/quickjs/`, draft `schemas/`, `tests/{contract,fixtures,negative,golden}` + schema fixtures, `scripts/ci/` lanes+validators, `bootstrap.sh`, v1.0 docs; product implementation begins after G0b |
| Old line | `cmake/PolyOrch*.cmake`, old `tests/`/`examples/` — old line only, maintenance-only for 90 days after v0.1.0 (LR2); history in git/`history-archive.md` |
| Governance | `.agents/` rules/memory/skills/roles/teams, `scripts/agents/` (AgentsKit submodule + PolyOrch extension), `scripts/check.sh` 33-leg census |

## Verification

| Check | Command | Result |
|---|---|---|
| Governance gates | `bash scripts/check.sh --strict` | ok=33 skip=0 optional_skip=0 fail=0 (2026-12-21; `next`) |
| CI lanes | `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}` | all six PASS 2026-12-21 |
| Bootstrap | `bash scripts/ci/test-bootstrap.sh`; `bash scripts/ci/clean-container-smoke.sh` | 61 checks/0 failures; clean-rootfs smoke PASS (~20 s) |
| QuickJS security | `bash scripts/ci/test-quickjs.sh`; `bash scripts/ci/quickjs-cve-drill.sh` | PASS (ASan/UBSan 1 s sample; CVE drill updates lock/provenance/notices/pins/release note) |
| Schemas/docs drafts | `python3 scripts/ci/validate-schemas.py`; `python3 scripts/ci/check-doc-examples.py` | 6 schema files, 46 fixtures, 7 JSON files ok; doc TOML examples validate |
| Old-line baseline | `bash tests/run.sh` (old line only) | pass=84 fail=15 skip=50 (2026-12-18 host baseline; not `next` evidence) |

## Open Items

- [ ] **T0A-8 user ruling (blocker)**: confirm AgentsKit license; push `a27213d`/
  `8002e14` to configured remote or approve local carry policy; until then
  `scripts/ci/check-agentskit-boundary.py` reports the unpinned fetch blocker and
  `--release-gate` blocks public distribution/archiving/pack copies.
- [ ] **G0a close**: fresh-context panel review of T0A-1..T0A-8 + fill §14.4 G0a record;
  then T0B-1..T0B-4 freeze (G0b).
- [ ] **Phase 1a/1b (after G0b)**: config/graph/lock/fs/JS/adapter/provider/CLI/
  provenance/scheduler vertical slice; release/wrapper/notices/old-glibc/benchmark/
  onboarding/governance docs; v0.1.0.
- [ ] **Phase 2a-1/2a-2/2b/2c**: protocol fixtures/plugins; providers/store/parallel/
  attestations/exporters/MCP/migrate; adapters/TUI/on-demand Xrepo/channels; platforms/
  IDE. **Phase 3**: measured-trigger candidates only with new rulings.
- [ ] **Operational follow-ups**: release credentials/protected env + custodian drill;
  exact v0.1.0 cutoff date/migration guide; GitHub attestation workflow UX re-verify in
  T2A2-5; managed store catalog/update automation; per-platform CI owner/cost; benchmark
  baseline/threshold ruling; T1B-4 clean-container package-manager matrix.

## History

Pre-2026-12-18 status detail is preserved unconditionally in `history-archive.md`.
Decisions live in `.agents/memorys/decisions.md` + `decisions/`; pitfalls in
`.agents/memorys/pitfalls.md`; agent-system backlog in `.agents/memorys/backlog.md`.
