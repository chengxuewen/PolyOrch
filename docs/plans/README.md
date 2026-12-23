# PolyOrch Plans Index

> **Single entry point for tracked implementation plans under `docs/plans/`.** The master
> roadmap is [`next-gen-orchestrator/PLAN.md`](./next-gen-orchestrator/PLAN.md); the single
> active implementation plan is [`d80-fullscreen-tui/PLAN.md`](./d80-fullscreen-tui/PLAN.md).
> Completed plans remain as history/evidence and are not re-executed.

## Plan Status

| Plan | Status | Scope | Relationship / next action |
|---|---|---|---|
| [Next-Generation Orchestrator](./next-gen-orchestrator/PLAN.md) | Tracked master roadmap | Phase 0a-3 roadmap, acceptance and open items (with `ARCHITECTURE/DESIGN/WHITEPAPER/BENCHMARK` companions) | Phase index only; §2.7 records D78/D80; not a per-task implementation plan |
| [D78 Examples and Self-Hosting](./d78-examples-selfhost/PLAN.md) | **Completed** (15/15 steps) | Root dogfood `polyorch.toml`, `examples/tutorial/` five-stack workspace, contract tests, tutorials | Implemented evidence; no remaining tasks |
| [D78 Executable TUI](./d78-executable-tui/PLAN.md) | **Completed** (13/13 steps); interaction model superseded | Line-oriented executable TUI, target snapshot/tree/details, streaming NDJSON, gates/PTY tests | The line mode remains as `--plain`/disabled fallback; full-screen interaction is superseded by D80 |
| [D80 Full-Screen Interactive TUI](./d80-fullscreen-tui/PLAN.md) | **Active, pending implementation** (0/15 steps) | Real full-screen TUI (ratatui/crossterm), signal/terminal lifecycle, cancellation, safety tests, A1-A13 acceptance matrix | **Only active implementation plan**; read this and its Related Plans section |
| D79 Front Door (`polyorch.sh cli\|tui`) | **Completed** (no separate `PLAN.md`) | Thin self-host wrapper with static `-h`, binary lookup, exec passthrough | Prerequisite for `./polyorch.sh tui`; recorded in `.agents/memorys/decisions.md` D79 and committed as `4652643` |
| [AgentsKit Governance Refactor](./agentskit-governance-refactor/PLAN.md) | **Completed** (22/22 steps) | Governance migration onto pinned AgentsKit submodule | Historical/implemented governance record; independent of product TUI/examples |
| [Agent Governance Port](./agent-governance-port/PLAN.md) | **Historical record** | 2026-12-18 governance-port plan of record | Historical governance context; independent of product TUI/examples |

## Reading Rule

1. Work only from the **Active** plan unless a new ruling/plan replaces it.
2. Completed plans keep their checkboxes and evidence for audit; do not rewrite or
   re-execute them.
3. D80 supersedes the D78 TUI plan's **deferred full-screen** interaction decision only;
   D78 line-mode behavior, tests, and the `--plain` fallback remain valid.
4. `.agents/memorys/decisions.md` holds binding adjudications (D78/D79/D80); this index
   only maps plans, not decisions.
