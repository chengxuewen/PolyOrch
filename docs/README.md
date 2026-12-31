# PolyOrch Documentation Hub

> This document is the index and reading entry point for the PolyOrch documentation
> library. `whitepaper.md` is the frozen v1.0 record; authority is federated across the
> documents below. The next-generation replacement architecture (D56-D65) is the working
> design baseline; phases 0a-2b passed locally on branch `next`, Phase 2c local
> prerequisite/ELF and IDE scope landed, and T3-0 opt-in metrics basis is recorded (old
> CMake surface lives on the old line, maintenance-only; contracts validate with
> `scripts/ci/validate-schemas.py`).

> **A scalable build orchestrator for polyglot monorepos.**
>
> *Adapter-based integration for heterogeneous build systems, environments, and package managers.*
>
> **面向多语言 monorepo 的可扩展构建编排器。**

---

## Doc Map

| Doc | Description |
| :--- | :--- |
| [Whitepaper](./whitepaper.md) | **Frozen v1.0 record** -- historical snapshot for brand naming, historical decisions, system architecture, and technical positioning. Not the working authority |
| [This index](./README.md) | Documentation index, navigation table, and reading paths for three audience types |
| [Architecture Design](./architecture.md) | **Target design baseline (D56-D65)**: invariants, system overview, core/embedded QuickJS/operation registry, four extension faces, config authority, platforms/Linux compatibility, lock/frozen/provenance, contributor bootstrap, security, phases, superseded whitepaper statements |
| [Tutorials](./tutorials.md) | Workflow learning path: v1 CLI/config/tasks/JS scripts/lock/frozen/platform prerequisites, public five-stack example workspace, self-hosting dogfood config, and executable TUI (full-screen Workspace Outline Targets+Tasks, mouse/scrollbar, Action Palette, log wrap/follow with `--plain` line fallback; G1a passed; Phase 1b pending) |
| [Examples](../examples/README.md) | Tracked public example workspaces for the five core stacks and deferred-language scope |
| [Plans Index](./plans/README.md) | Index of tracked implementation plans: completed D81 TUI usability/mouse/Workspace Outline plan, D80 full-screen TUI and D78/D79 workstreams, governance history, and the master roadmap |
| [Module Reference](./modules/00-overview.md) | Target module/crate internals reference: contracts, dependency workflow, error model, testing strategy, planned surface inventory, external providers/third-party face |
| [Adapters and Providers](./derived/adapters.md) | Working product surface: four extension faces, v1/Phase 2 adapters/providers, built-in ops vs native packaging |
| [Device and Simulator Lifecycle](./derived/devices.md) | Built-in device face: profiles/env/sdk paths, device CLI commands, safety tiers, platform capability matrix, diagnostics and limits |
| [Environment, Platforms, Dependencies](./derived/environment.md) | Embedded QuickJS script stack, Pixi/host-first tool discovery, narrow managed store, contributor bootstrap/onboarding, platform IDs + structured prerequisites, Linux binary compatibility, DependencyProvider |
| [CLI and Configuration](./derived/cli.md) | `polyorch` command surface, `polyorch.toml` schema/rules/tasks, lock/frozen modes, log paths, diagnostics/exit codes |
| [Metrics and Opt-in Export](./derived/metrics.md) | T3-0 formula-version-1 metrics over archived run ledgers, no silent telemetry, validation fixtures |
| [Onboarding](./derived/onboarding.md) | Fresh CI setup-pixi, Dev Container notes, mirror persistence, bootstrap package-manager matrix |
| [Migration and Cutover](./derived/migration.md) | Old-line maintenance/90-day archive policy, v0.1.0 cutover checklist, explicit migration rules |
| [Naming](./derived/naming.md) | Brand naming origin, naming rules, PBOS, historical decisions and positioning convergence |
| [Competitive Analysis](./derived/competitive-analysis.md) | Sourced comparison summary and PolyOrch differentiation (unverified historical competitor claims marked TBD) |
| [Project Outline](./derived/outline.md) | Goals/non-goals, architecture summary, roadmap summary linked to the tracked plan |
| [Reference Profiles](./reference/README.md) | Externally-sourced profiles of 12 related projects (research zone, C2 sourcing rule) |
| [Reuse-First: Supplier](./governance/reuse-first-supplier.md) | Supplier-side projection of the workspace reuse-first charter: face intake procedure, inventory pointer, managed-region contract, guardrails |
| [Memory MCP Runbook](./governance/memory-mcp-runbook.md) | Local operational runbook for the derived read-only basic-memory MCP: update workflow, sync + memory-index refresh, FastEmbed cache/offline, probe lanes, failure handling, owner |
| [Agent Governance Port Plan](./plans/agent-governance-port/PLAN.md) | Tracked plan for porting the agent-governance system: adjudicated scope, target architecture, phases, acceptance, and rollback |
| [Next-Generation Whitepaper](./plans/next-gen-orchestrator/WHITEPAPER.md) | History, decision path, replacement rationale, and D56-D65 adjudication records |
| [Next-Generation Architecture](./plans/next-gen-orchestrator/ARCHITECTURE.md) | Target architecture: four extension faces, coupling rules, lock/provenance, platform and script policy |
| [Next-Generation Design](./plans/next-gen-orchestrator/DESIGN.md) | Detailed contracts: TOML/lock schemas, adapter/provider traits, JSON-RPC protocol, CLI, release and test design, C2 evidence notes |
| [Next-Generation Plan](./plans/next-gen-orchestrator/PLAN.md) | Tracked phased implementation plan (Phase 0-3), acceptance criteria, risks, and open items |
| [AgentsKit Governance Refactor Plan](./plans/agentskit-governance-refactor/PLAN.md) | Tracked plan for adopting AgentsKit (implemented 2026-12-21): nine adjudications, target layout, migration tasks, verification, and rollback |
| [AgentsKit Absorption Plan](./plans/agentskit-absorption/PLAN.md) | Tracked plan for full absorption of agent-governance mechanisms into AgentsKit (adjudicated 2026-12-31, panel-revised: 6/6 + 8/8; not started): baseline inventory, CLI contract, pin/guard rules, phases P1-P5, acceptance matrix, rollback |

**Authority note**: authority is federated -- each document answers for its own subject,
and `whitepaper.md` is the frozen v1.0 record rather than the arbiter of product facts.
The directory a document lives in states its class: `derived/` is the working product
surface, `modules/` together with `architecture.md` is the design baseline (target
architecture D56-D65; invariants and empirically verified findings), `reference/` is
externally sourced, `governance/` holds projections of workspace charters (the normative
source lives in the parent workspace docs tree) plus local operational runbooks/evidence
records, and `plans/` holds tracked implementation
plans. This directory's root holds four anchors: this hub, the record, the design
baseline, and the learning path ([Tutorials](./tutorials.md)). **Every document must
source its external facts** -- see `.agents/memorys/conventions.md` C2.

---

## Reading Paths

| Reader | Suggested order | Purpose |
| :--- | :--- | :--- |
| Newcomer (what is this project?) | Whitepaper (historical) -> Architecture Design -> Project Outline -> Naming -> CLI -> (optional) Environment & Dependencies -> (optional) Competitive Analysis | Build a holistic understanding of PolyOrch's positioning and target workflow |
| Architect (evaluating system design) | Architecture Design -> Next-Generation Architecture -> Next-Generation Design -> Adapters -> Environment & Dependencies -> Next-Generation Plan | Evaluate invariants, extension faces, embedded QuickJS script stack, platform/Linux compatibility, lock/frozen, and phase boundaries |
| Contributor (joining development) | Architecture Design -> Module Reference -> CLI -> Tutorials (including D65 bootstrap contract and example workspace) -> Examples -> Next-Generation Design -> Next-Generation Plan (Phase 0/1 acceptance) | Understand target contracts, planned surfaces, and implementation sequence before coding on branch `next` |

---

> **PolyOrch: A scalable build orchestrator for polyglot monorepos.**
