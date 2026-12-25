# PolyOrch Plans Index

> **Single entry point for tracked implementation plans under `docs/plans/`.** The master
> roadmap is [`next-gen-orchestrator/PLAN.md`](./next-gen-orchestrator/PLAN.md). D82
> [`d82-toolchain-management/PLAN.md`](./d82-toolchain-management/PLAN.md) is
> **implemented locally** (adjudication closed with 10/10 rulings on 2026-12-23; Tasks
> 1-6 landed with A1/A2 gate approval; evidence and review disposition in
> [`../governance/d82-toolchain-evidence.md`](../governance/d82-toolchain-evidence.md)).
> [`tui-action-affordances/PLAN.md`](./tui-action-affordances/PLAN.md) is **implemented
> locally 2026-12-23** (adjudication closed 3/3 user-adjudicated one by one; footer,
> palette, clickable footer hints, mouse entry, tests and negative proofs landed).
> D81 [`d81-tui-usability/PLAN.md`](./d81-tui-usability/PLAN.md) is **completed** (20/20
> steps; evidence in [`../governance/d81-tui-evidence.md`](../governance/d81-tui-evidence.md)).
> [`d80-fullscreen-tui/PLAN.md`](./d80-fullscreen-tui/PLAN.md) is **completed**
> (15/15 steps; evidence in [`../governance/d80-tui-evidence.md`](../governance/d80-tui-evidence.md)).
> Completed plans remain as history/evidence and are not re-executed; D82 is implemented
> locally with no remaining implementation tasks (no push/public release/remote CI claim).
> The TUI action-affordances plan is implemented locally with no remaining tasks.
> [`tui-ide-layout/PLAN.md`](./tui-ide-layout/PLAN.md) is **implemented locally
> 2026-12-23** (8 layout rulings + 6 panel-response rulings D86/D87; round-2 panel
> review findings addressed; analysis in
> [`tui-ide-layout/DESIGN.md`](./tui-ide-layout/DESIGN.md); evidence in
> [`../governance/tui-ide-layout-evidence.md`](../governance/tui-ide-layout-evidence.md)).
> [`tui-hardening/PLAN.md`](./tui-hardening/PLAN.md) is **implemented locally
> 2026-12-24** (D93 delegated adjudication plus two user-adjudicated walkthrough
> rounds from the five-role reviews of `47efdbe`; analysis in
> [`tui-hardening/DESIGN.md`](./tui-hardening/DESIGN.md); evidence in
> [`../governance/tui-hardening-evidence.md`](../governance/tui-hardening-evidence.md)).
> [`deps-toolchain/PLAN.md`](./deps-toolchain/PLAN.md) is **implemented locally
> 2026-12-25** (Tasks 1-7 landed; D94 adopted; CLI/TUI walkthrough resolved A/A/A;
> analysis in [`deps-toolchain/DESIGN.md`](./deps-toolchain/DESIGN.md); evidence in
> [`../governance/deps-toolchain-evidence.md`](../governance/deps-toolchain-evidence.md)).
> [`deps-toolchain-revision/PLAN.md`](./deps-toolchain-revision/PLAN.md) is
> **implemented locally 2026-12-25** (D95, 6/6 user-adjudicated one by one;
> dependency state layout/fingerprints, materialization scope, TUI session
> env/toolchain switching; analysis in
> [`deps-toolchain-revision/DESIGN.md`](./deps-toolchain-revision/DESIGN.md);
> evidence in [`../governance/deps-toolchain-evidence.md`](../governance/deps-toolchain-evidence.md);
> D96 qualifies parts of this plan).
> [`local-state-architecture/PLAN.md`](./local-state-architecture/PLAN.md) is
> **implemented locally 2026-12-25** (D96, 8/8 user-adjudicated one by one;
> reuse/frozen markers, rebuild journal/recovery, activation fingerprint scope,
> state-path confinement, legacy handling, system-toolchain cache isolation, v1
> observability, provider state-root/local-state ownership; analysis in
> [`local-state-architecture/DESIGN.md`](./local-state-architecture/DESIGN.md);
> evidence in
> [`../governance/local-state-architecture-evidence.md`](../governance/local-state-architecture-evidence.md)).

## Plan Status

| Plan | Status | Scope | Relationship / next action |
|---|---|---|---|
| [Next-Generation Orchestrator](./next-gen-orchestrator/PLAN.md) | Tracked master roadmap | Phase 0a-3 roadmap, acceptance and open items (with `ARCHITECTURE/DESIGN/WHITEPAPER/BENCHMARK` companions) | Phase index only; §2.7 records D78/D80; not a per-task implementation plan |
| [D78 Examples and Self-Hosting](./d78-examples-selfhost/PLAN.md) | **Completed** (15/15 steps) | Root dogfood `polyorch.toml`, `examples/tutorial/` five-stack workspace, contract tests, tutorials | Implemented evidence; no remaining tasks |
| [D78 Executable TUI](./d78-executable-tui/PLAN.md) | **Completed** (13/13 steps); interaction model superseded | Line-oriented executable TUI, target snapshot/tree/details, streaming NDJSON, gates/PTY tests | The line mode remains as `--plain`/disabled fallback; full-screen interaction is superseded by D80 |
| [D80 Full-Screen Interactive TUI](./d80-fullscreen-tui/PLAN.md) | **Completed** (15/15 steps) | Real full-screen TUI (ratatui 0.29/crossterm 0.28.1), signal/terminal lifecycle, cancellation, safety tests, A1-A13 acceptance matrix | Implemented and verified locally; evidence [`../governance/d80-tui-evidence.md`](../governance/d80-tui-evidence.md); see Related Plans section |
| [D81 TUI Usability, Mouse, and Unified Workspace Outline](./d81-tui-usability/PLAN.md) | **Completed** (20/20 steps) | Mouse + keyboard fallback, responsive layout/footer/styles, scrollbar drag, unified Targets+Tasks outline with Needs/Used by references, Action Palette, log wrap/follow, details scroll, filter/refresh/feedback, B1-B9 acceptance | Implemented and verified locally; evidence [`../governance/d81-tui-evidence.md`](../governance/d81-tui-evidence.md); P0+P1 and four P2 adjudications recorded 2026-12-23 |
| [D82 Toolchain, Environment, and Package Manager Integration](./d82-toolchain-management/PLAN.md) | **Implemented locally (Tasks 1-6)** (10/10 rulings + A1/A2 gate approval) | Bundled pixi, tutorial/root pixi environments, clean-env target delivery, TUI environment/deps/exec nodes and tool details, uv/PyPI boundary, on-demand pixi provisioning, `--env` binding switch, Node package_manager selector, cache/offline policy, release/license/gate updates | Completed locally; evidence and review disposition in `docs/governance/d82-toolchain-evidence.md`; no push/public release/remote CI claim |
| [TUI Action Affordances and Footer Redesign](./tui-action-affordances/PLAN.md) | **Implemented locally 2026-12-23** (adjudication 3/3 + implementation) | Contextual 3-5 action hints, clickable footer action hints + Actions/Ctrl-P palette entry, registry-driven footer/help/palette, context-aware palette ordering, keyboard parity and `--no-mouse` preservation | Completed locally; deferred right-click/double-click/keymap items recorded in plan; no push/public release/remote CI claim |
| [TUI IDE Layout](./tui-ide-layout/PLAN.md) | **Implemented locally 2026-12-23** (8 layout + 6 panel-response rulings D86/D87 + D88 panel collapse/zoom; seven tasks) | Fixed IDE shell with Workspace over Files, context Main (Details/file preview/edit), bottom Logs; per-pane collapse stubs, W/F rail, z zoom, title buttons; strict FsRoot primitives; protected state dirs/ancestors/descendants; edit gate + Show all; draft-only new file, split/join EOL/UTF-8 fidelity, full file modals | Completed locally; analysis in [`tui-ide-layout/DESIGN.md`](./tui-ide-layout/DESIGN.md); evidence in [`../governance/tui-ide-layout-evidence.md`](../governance/tui-ide-layout-evidence.md); no push/public release/remote CI claim |
| [TUI Hardening](./tui-hardening/PLAN.md) | **Implemented locally 2026-12-24** (D93 + two user-adjudicated walkthrough rounds; all 12 tasks/negative proofs/final gates passed) | Action/verb engine and modifier discipline, fail-closed batch capability, Clean confirmation everywhere, fallback Files access and rect fixes, modal semantics, stream/cancel/exit fixes, edit limits/undo/preview, filesystem/security/WriteOutcome durability, docs/evidence/Orca sync, terminal/test split with migration/acceptance/negative-proof matrices | Analysis/rulings in [`tui-hardening/DESIGN.md`](./tui-hardening/DESIGN.md); evidence in [`../governance/tui-hardening-evidence.md`](../governance/tui-hardening-evidence.md); real Orca GUI acceptance remains open; no push/public release/remote CI claim |
| [Dependency Toolchain and Provider Tooling](./deps-toolchain/PLAN.md) | **Implemented locally 2026-12-25** (Tasks 1-7; D94 adopted; CLI/TUI A/A/A resolved) | Explicit system/Pixi toolchain env selection, provider executable source (`system`/`toolchain`/`managed`), managed pinned vcpkg bundle lifecycle, workspace-local Conan home/profile, `polyorch deps install`, CLI `--toolchain` override, TUI Details/actions | Evidence in [`../governance/deps-toolchain-evidence.md`](../governance/deps-toolchain-evidence.md); no push/public release/remote CI claim |
| [Dependency State Isolation and TUI Environment Switching](./deps-toolchain-revision/PLAN.md) | **Implemented locally 2026-12-25** (D95, 6/6 A; D96 qualifies parts) | Dependency state scoped by binding+toolchain, local fingerprints, staged locked rebuild, target-scoped materialization, `deps install` explicit prewarm, TUI linked session Activate/Reset | Analysis in [`deps-toolchain-revision/DESIGN.md`](./deps-toolchain-revision/DESIGN.md); evidence in [`../governance/deps-toolchain-evidence.md`](../governance/deps-toolchain-evidence.md); D96 supersede note in plan/design |
| [Local State Architecture Hardening](./local-state-architecture/PLAN.md) | **Implemented locally 2026-12-25** (D96, 8/8 A; implementation `18346c4`) | Completion markers/reuse, journaled crash recovery, selected-env activation fingerprints, `.polyorch` confinement/permissions, legacy ownership handling, system-toolchain cache isolation, doctor observability, provider state-root/local-state ownership | Analysis in [`local-state-architecture/DESIGN.md`](./local-state-architecture/DESIGN.md); evidence in [`../governance/local-state-architecture-evidence.md`](../governance/local-state-architecture-evidence.md); D96 qualifies D95 |
| D79 Front Door (`polyorch.sh cli\|tui`) | **Completed** (no separate `PLAN.md`) | Thin self-host wrapper with static `-h`, binary lookup, exec passthrough | Prerequisite for `./polyorch.sh tui`; recorded in `.agents/memorys/decisions.md` D79 and committed as `4652643` |
| [AgentsKit Governance Refactor](./agentskit-governance-refactor/PLAN.md) | **Completed** (22/22 steps) | Governance migration onto pinned AgentsKit submodule | Historical/implemented governance record; independent of product TUI/examples |
| [Agent Governance Port](./agent-governance-port/PLAN.md) | **Historical record** | 2026-12-18 governance-port plan of record | Historical governance context; independent of product TUI/examples |

## Reading Rule

1. D82, TUI action affordances, the TUI IDE layout, and TUI hardening (D93) are
   implemented locally with evidence/verification recorded; all task slices landed
   under explicit user approval.
2. Completed plans keep their checkboxes and evidence for audit; do not rewrite or
   re-execute them.
3. D80 completed the D78 TUI plan's deferred full-screen interaction upgrade; D81
   completed the usability upgrade (Workspace Outline Targets+Tasks, mouse/scrollbars,
   log wrap/follow, details scroll, Action Palette); D78 line-mode behavior, tests, and
   the `--plain`/disabled fallback remain valid.
4. `.agents/memorys/decisions.md` holds binding adjudications (through D96);
   this index only maps plans, not decisions.
