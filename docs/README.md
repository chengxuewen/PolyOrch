# PolyOrch Documentation Hub

> This document serves as the index and reading entry point for the PolyOrch documentation library. `whitepaper.md` is the frozen v1.0 record; authority is federated across the documents below.

> **A scalable build orchestrator for polyglot monorepos.**
>
> *Adapter-based integration for heterogeneous build systems, environments, and package managers.*
>
> **面向多语言 monorepo 的可扩展构建编排器。**

---

## Doc Map

| Doc | Description |
| :--- | :--- |
| [Whitepaper](./whitepaper.md) | **Frozen v1.0 record** -- the historical snapshot for brand naming, historical decisions, system architecture, and technical positioning. Not the working authority |
| [This index](./README.md) | Documentation index, navigation table, and reading paths for three audience types |
| [Architecture Design](./architecture.md) | Design baseline: invariants, layered view, data flow, debug surface, reproducibility boundary, bridge priority, and open decisions |
| [Tutorials](./tutorials.md) | **Hands-on learning path** -- getting started, first rust build, bindings track, pixi environments, host embedding, test suites |
| [Module Reference](./modules/00-overview.md) | Internals reference: the contract, dependency and development workflow, error model, testing strategy, and the shipped function inventory |
| [Adapters](./derived/adapters.md) | CMake / Xmake / Meson / Colcon adapter details and IDE debugging |
| [Environment & Dependencies](./derived/environment.md) | Pixi environment management and vcpkg / Conan / Xrepo dependency unification |
| [CLI](./derived/cli.md) | `polyorch` command reference and `polyorch.toml` / `xmake.lua` configuration examples |
| [Naming](./derived/naming.md) | Naming origin, naming rules, historical decisions, and positioning convergence |
| [Competitive Analysis](./derived/competitive-analysis.md) | Full benchmarking against Bazel / Buck2 / Pants / moon / Aster / Guild / colcon |
| [Project Outline](./derived/outline.md) | Goals / Non-Goals, layer breakdown, doc map, and milestones (proposed) |
| [Reference Profiles](./reference/README.md) | Externally-sourced profiles of 12 related projects (build orchestrators, build engines, environment/packaging managers). A research zone, bound by C2's sourcing rule |
| [Reuse-First: Supplier](./governance/reuse-first-supplier.md) | Supplier-side projection of the workspace reuse-first charter (parent ledger C60): face intake procedure, inventory pointer, managed-region contract, guardrails |
| [Agent Governance Port Plan](./plans/agent-governance-port/PLAN.md) | Tracked plan for porting the agent-governance system: adjudicated scope, target architecture, phases, acceptance, and rollback |
| [Next-Generation Whitepaper](./plans/next-gen-orchestrator/WHITEPAPER.md) | English formal edition of the v0.2 discussion draft plus D56 adjudication record: history, decision path, replacement rationale |
| [Next-Generation Architecture](./plans/next-gen-orchestrator/ARCHITECTURE.md) | Approved target architecture for the replacement CLI: four extension faces, coupling rules, lock/provenance, platform and script policy |
| [Next-Generation Design](./plans/next-gen-orchestrator/DESIGN.md) | Detailed contracts: TOML/lock schemas, adapter/provider traits, JSON-RPC protocol, CLI, release and test design |
| [Next-Generation Plan](./plans/next-gen-orchestrator/PLAN.md) | Phased implementation plan (Phase 0-3), acceptance criteria, risks, and open items for the new development line |

**Authority note**: authority is federated -- each document answers for its own subject, and `whitepaper.md` is the frozen v1.0 record rather than the arbiter of product facts. The directory a document lives in states its class: `derived/` is the working product surface, `modules/` together with `architecture.md` is the design baseline (decisions, invariants, and empirically verified findings), `reference/` is externally sourced, `governance/` holds projections of workspace charters (the normative source lives in the parent workspace docs tree), and `plans/` holds tracked implementation plans. This directory's root holds four anchors: this hub, the record, the design baseline, and the learning path ([Tutorials](./tutorials.md)). **Every document must source its external facts** -- see `.agents/memorys/conventions.md` C2.

---

## Reading Paths

| Reader | Suggested order | Purpose |
| :--- | :--- | :--- |
| Newcomer (what is this project?) | Whitepaper → Naming → CLI → (optional) Environment & Dependencies → (optional) Competitive Analysis | Quickly build a holistic understanding of PolyOrch's positioning and usage |
| Architect (evaluating system design) | Whitepaper → Architecture Design → Adapters → Environment & Dependencies → Competitive Analysis → Project Outline | Evaluate the layered architecture, adapter mechanism, and open questions |
| Contributor (joining development) | Whitepaper → Architecture Design → CLI → Adapters → Project Outline (milestones proposed) → Environment & Dependencies | Master the architectural constraints and proposal scope that implementation depends on |

---

> **PolyOrch: A scalable build orchestrator for polyglot monorepos.**
