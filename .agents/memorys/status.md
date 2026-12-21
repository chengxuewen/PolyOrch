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
| Target stack | Rust CLI + closed static TOML (`polyorch.toml`), embedded official Bellard QuickJS `2026-06-04` single JS stack + minimal `polyorch.fs` host API, single Rust `copy`/`link` registry + fd-relative fs layer, four extension faces + Phase 2a-1 four-face JSON-RPC plugin protocol, portable per-platform lock, core-computed provenance/artifacts, four versioned machine contracts; Linux x64 + Pixi v1; phases 0a/0b/1a/1b/2a-1/2a-2/2b/2c/3; D65 single contributor `bootstrap.sh` contract (D56-D65; not implemented yet) |
| Current source tree | Old CMake helper surface (`cmake/`, old `tests/`, `examples/`) = old line maintenance-only (D16/D61/R1) until branch `next` cutover |
| Vendored deps | 58 Xmake agent skills (Apache-2.0, pinned `ef67caa`), retired to `docs/reference/xmake-skills/` (D31), C5-verified |
| Language policy | English for all artifacts; Chinese only AI chat, `.omo/` plan docs, `README_zh.md` — C4 |
| Git | `main`; development branch `feat/agent-governance-port`; replacement line long-lived branch working name `next` |

> Working-copy location is intentionally not stated here (C6); see D10 and git-excluded plan zone.

## Phase

**Target architecture and docs revised through D65; implementation not started.** D64
closed the third-round expert-panel review (13 decisions, all A) covering lock/local-state,
honest frozen tiers, artifact handoff, closed config schema, adapter/provider cards,
QuickJS 2026-06-04/security/notices, JS host API, fs/archive safety, scheduler/lifecycle,
provenance/redaction/release guard, machine contracts/CLI/schemas/diagnostics, plugin
JSON-RPC protocol/fixtures, and phases 0a/0b/1a/1b/2a-1/2a-2/2b/2c/3. D65 added the
single root `bootstrap.sh` contributor contract (v1 Linux x64; `-h`/`--help`, A+ compiler
probe/consent install, `--mirror cn`, `--release`, `CC`/virtual-env reuse;
`rust-toolchain.toml`/`Cargo.lock`/MSRV; pinned rustup-init; no default Zig/Pixi/Nix;
separate from `polyorch init`/`doctor` and runtime `--frozen`). Old CMake line remains
maintenance-only; Phase 0a/0b not started. D66 AgentsKit refactor implemented 2026-12-21.

## Modules (Target vs Current)

| Area | What |
|---|---|
| Target core modules | `polyorch-config` closed static TOML schema v1; `polyorch-core` graph/planner/scheduler/operations/fd-relative fs/provenance; `polyorch-script` embedded QuickJS `2026-06-04` + host API/runner; `polyorch-adapters` (v1 CMake/Cargo/process); `polyorch-providers` (v1 Pixi/system); `polyorch-cli`/`polyorch-lock`; `schemas/` seven files (`polyorch`, `polyorch-lock`, `query`, `events`, `diagnostics.json`+`diagnostics.schema.json`, `provenance`); repo root `bootstrap.sh`/`rust-toolchain.toml`/`Cargo.lock` (D65); see `docs/modules/00-overview.md`, DESIGN §1 |
| Current old-line modules | `cmake/PolyOrch*.cmake` helpers, old `tests/`/`examples/` — maintenance-only; historical inventory in git history |
| Scripts / governance | Old `bootstrap.sh`/`polyorch.sh` front door, `scripts/check.sh`, `gate.sh`, governance under `scripts/agents/`; `.agents/` rules/memory/skills/roles/teams |

## Verification

| Check | Command | Result |
|---|---|---|
| Governance gates | `bash scripts/check.sh --strict` | ok=25 skip=0 optional_skip=1 fail=0 (2026-12-21; optional `legacy-gate` skipped because `ninja`/C++/`cargo` absent on host; D66 verified; AgentsKit 0 errors/0 warnings) |
| Old-line CMake unit suite baseline | `bash tests/run.sh` | pass=84 fail=15 skip=50 on 2026-12-18 host baseline (environment-conditioned; old line only) |
| Next-generation tests | not available | Implementation not started; test plan in `docs/modules/04-testing-strategy.md` and DESIGN §9 |

## Open Items

- [ ] **Next-generation implementation (D56-D65)**: not started. Phase 0a decisions/basis
  (branch `next`, dual license, Rust workspace + D65 `bootstrap.sh`/`rust-toolchain.toml`/
  `Cargo.lock`, vendored QuickJS 2026-06-04 build lane, closing exact field/spelling/
  numeric protocol table/registry/parser defaults, v1-valid fixture/examples/schema drafts,
  docs cleanup, benchmark protocol/CI skeleton) → 0b schema/protocol freeze gate; 1a core
  vertical slice → 1b release/adoption; 2a-1 four-face protocol fixtures → 2a-2 providers/
  store/parallel/attestations/SARIF+JUnit exporters; 2b adapters; 2c platforms.
- [x] **AgentsKit governance refactor (D66, 2026-12-21)**: Tasks 1-5 done (schema 3/2
  config, teams + tracked `.opencode/agents`, thin `agents-cli`, retired `mcp-links.py`).
- [ ] **AgentsKit follow-ups (D66)**: confirm license before public distribution or
  pack copy; push local upstream fix `a27213d` and keep submodule pin synced; future
  opt-in pack adoption needs a ruling.
- [ ] **Branch/cutover policy (0a/1b)**: finalize working branch name `next`, old/new
  governance+CI workflow separation, old-line maintenance window end date, and user
  migration guide final content (R1 policy resolved).
- [ ] **D64 implementation details/Phase 0a**: exact protocol application error-code
  numbers/version matching table; platform prerequisite schema spelling/`distro_constraint`
  grammar/ELF scanner library; initial diagnostic registry list; JSON Schema draft/tooling;
  QuickJS snapshot digest/patch maintenance owner; release credentials; managed store
  catalog entries/update automation; CI runner ownership/cost; old-glibc pinned image
  digest/measured baseline; benchmark baseline numbers/thresholds later ruling.
- [ ] **D65 implementation details (Phase 0a/1b)**: exact pinned `rustup-init` version/
  SHA-256 + update owner/procedure; per-distro package-manager command matrix in clean
  containers; mirror endpoint maintenance (TUNA/RsProxy checked 2026-12-21); optional Dev
  Container docs; future zero-sudo private Zig compiler only on explicit demand + ruling.
- [ ] **Phase 3 candidates (measured triggers + opt-in exported metrics + new ruling)**:
  task cache, affected analysis, remote execution/cache, WASM plugins, offline mirrors/
  SBOM, Bundle/CAS + future CacheBackend/BundleStore, Starlark/Pkl/CUE, selective
  Bazel/Buck2 evaluation.
- [ ] **Governance/adoption docs (1b)**: `CONTRIBUTING.md` (incl. bootstrap/mirror/
  virtual-env guidance), `SECURITY.md` (PolyOrch disclosure + QuickJS watch), DCO/CLA
  sign-off decision, license transition note (old Apache-2.0 -> new MIT OR Apache-2.0),
  release credential backup/second custodian, docs single-source cleanup.
- [ ] **T-H7 legacy-knob removal (old line)**: remove `PolyOrch_{RUST,NODE,PYTHON}_VSCODE_DEBUG`
  compat reads when zero grep hits and one minor cycle.
- [ ] **Old-line deferred items (maintenance)**: D10.4 residual; python face beta corpus;
  Rust deferred register; O2/O5 whitepaper claims; Guild/CLion DAP claim review.
- [x] **D65 contributor bootstrap (2026-12-21)**: A+ `bootstrap.sh` contract written
  back across docs/AGENTS/constraints/status/decisions; generated layers synced.
- [x] **D64 adjudications (2026-12-21)**: 13/13 ruled A and written back across
  docs/AGENTS/constraints/status/decisions.
- [x] **O4** closed 2026-11-04 (Conan in Pixi env; vcpkg via third-party face) —
  `history-archive.md:297-300`.
- [x] **OpenSpec coverage**: six `openspec-*` skills removed under D55.

## History

Pre-2026-12-18 status detail (old-line modules, verification logs, resolved items) is
preserved verbatim in `.agents/memorys/history-archive.md`. Decisions live in
`.agents/memorys/decisions.md` + `decisions/`; pitfalls in `.agents/memorys/pitfalls.md`;
agent-system backlog in `.agents/memorys/backlog.md`.
