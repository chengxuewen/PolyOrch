# PolyOrch Plans Index

> **Single entry point for tracked implementation plans under `docs/plans/`.** The master
> roadmap is [`next-gen-orchestrator/PLAN.md`](./next-gen-orchestrator/PLAN.md).
> [`agentskit-absorption/PLAN.md`](./agentskit-absorption/PLAN.md) is **implemented
> locally 2026-12-31** (adjudicated 6/6 + panel review + 8/8; P1-P5/P5-6 landed;
> evidence [`../governance/agentskit-absorption-evidence.md`](../governance/agentskit-absorption-evidence.md);
> upstream 11 local AgentsKit commits not pushed, pin `b8826d1` carry policy): full
> absorption of agent-governance mechanisms into AgentsKit with baseline inventory,
> CLI contract, pin/staged-transport rules, phases P1-P5 and acceptance matrix. D82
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
> [`install-lifecycle/PLAN.md`](./install-lifecycle/PLAN.md) is **implemented
> locally 2026-12-28** (D99 install lifecycle 5/5 + follow-up 5/5 + F5 code-name
> correction A; dependency-example consolidation 6/6 from 2026-12-25; evidence
> [`../governance/install-lifecycle-evidence.md`](../governance/install-lifecycle-evidence.md);
> one real vcpkg/Conan first/repeat install item remains environment-blocked).
> [`target-actions/PLAN.md`](./target-actions/PLAN.md) is the
> consolidated action plan: core action model **implemented locally 2026-12-25**
> (11/11 adjudications; evidence and honest limits in
> [`../governance/target-actions-evidence.md`](../governance/target-actions-evidence.md);
> design in [`target-actions/DESIGN.md`](./target-actions/DESIGN.md)), with
> **TUI action state (4/4), expert-panel audit remediation (6/6), and
> example/action follow-ups F1-F5 (5/5) implemented locally 2026-12-27** with
> N22-N26 negative proofs observed red then restored green. The former separate
> `tui-action-state/PLAN.md` and `target-actions-remediation/PLAN.md` documents
> are merged into it. [`logging-contract/PLAN.md`](./logging-contract/PLAN.md)
> is **implemented locally 2026-12-27** (D98, 4/4 plus timestamp/code-location
> link extension 3/3, follow-up 3/3, F2 design 3/3, F1/F2 implementation
> design 2/2 user-adjudicated one by one; N28-N49 observed red/green, evidence
> `docs/governance/logging-contract-evidence.md`): shared event-log
> severity/timestamp projection, inline structured link segments/task blocks,
> live external-command `taskLog` streaming with raw-chunk framing/redaction,
> and a declarative all-example/target/action log contract matrix.
> [`bindings-example/PLAN.md`](./bindings-example/PLAN.md) is **base scope,
> H1/R13, and post-H1 dist-structure follow-ups implemented and verified locally
> 2026-12-29** (R1-R10 + R12 + R13/H1, R11 superseded; 12 follow-up rulings
> recorded as D100; 804 workspace tests; 136 PASS real-smoke cells; N63-N109
> red/green; evidence
> [`../governance/bindings-example-evidence.md`](../governance/bindings-example-evidence.md)):
> a Rust-core crate depending on a C++ utility library with
> C/C++/Python/C#/JS-TS Node bindings and a browser TS/JS web UI via a local
> Node HTTP bridge; per-target staging under `dist/install/bindings/<target>/`
> with lean/core-split staging, C/C++ SDK CMake/pkg-config/SONAME/`$ORIGIN`
> contract, dedicated legacy-only `clean-staging-root`, additive describe/TUI
> install metadata, and a per-ecosystem self-contained release builder under
> `dist/release/bindings/<platform>/<version>/` with manifest/checksums/SBOM.
> Tasks remain four thin combination group aliases (`install_native`,
> `install_native_web`, `install_python_csharp`, `install_all`); R1 is the sole
> narrow core clean-planning fix.
> [`parallel-build/PLAN.md`](./parallel-build/PLAN.md) is **adjudicated 2026-12-29,
> revised after expert-panel-review 2026-12-29, implemented locally 2026-12-29**
> (D101 4/4 + addenda 1/4 + 2/1 user-adjudicated one by one; evidence
> [`../governance/parallel-build-evidence.md`](../governance/parallel-build-evidence.md)): one shared CPU
> job budget (`--jobs auto = 2/3 effective CPUs`) with outer `--workers`, shared
> FIFO jobserver without outer token consumption, conservative memory admission
> guard, typed `[parallel]` excluded from the resolution lock digest,
> deterministic plan policy vs runtime observations, TUI display/session-only
> `Parallel settings`; revision adds lower-bound concurrency assertions,
> registered `scripts/ci/test-parallel-real.sh --self-test` + nightly
> `parallel-build-real-nightly`, exact schema/provenance/diagnostic/TUI gate
> artifacts, fallback policy, adapter×verb eligibility table and executable
> N110-N127; local implementation verified (822 tests, real parallel smoke 11/11 PASS); full N110-N127 mutation campaign and runtime old-tool probe remain honest limits; no commit/push/release.
> [`agentskit-upstream-feedback/PLAN.md`](./agentskit-upstream-feedback/PLAN.md)
> is **adjudicated 2026-12-29; revised after review 2026-12-29; implementation
> not started** (7/7 user-adjudicated one by one, all A; no upstream
> change/push/release claim):
> phased feedback batches for root-doc ownership/budgets, adapter field-loss
> diagnostics, optional structured memory, skill trigger/reference checks,
> rule reference and mount/MCP locks, lightweight governance checks/templates,
> and PolyOrch LR-4 pilot close-out.
> [`mcp-usage-cli/PLAN.md`](./mcp-usage-cli/PLAN.md) is **adjudicated
> 2026-12-30 (24/24 user-adjudicated one by one; revised after first
> expert-panel review and second expert-panel re-review 2026-12-30);
> implemented in local commits 2026-12-30 (no push/pin bump)**: read-only
> `mcp usage` view with opt-in snapshot
> watch, owned by AgentsKit upstream (`agents-kit mcp usage`) and thinly
> forwarded by PolyOrch (`./polyorch.sh mcp usage`); second/third-level
> `-h/--help` required; cache integrity/subprocess/watch/error/help/test-matrix
> hardening frozen; no daemon/OTel/real-time reader or `mcp top` alias.
> [`memory-mcp-proactive-use/PLAN.md`](./memory-mcp-proactive-use/PLAN.md) is
> **adjudicated 2026-12-30 (30/30 user-adjudicated one by one: 9 initial +
> 5 post-second-panel + 1 freshness follow-up + 5 post-third-panel + 6
> post-first-re-review + 4 final-re-review; revised after five expert panels;
> final re-review 4/4 approve); implemented locally 2026-12-30 (local commits,
> local pin carry, no upstream push)**: proactive read-only memory MCP routing/write
> model/ownership alignment, backend-aware upstream descriptor API + PolyOrch
> machine-readable env policy, derived-memory gate coverage, exact fail-closed
> env allowlist/local-only routing + Pixi `task.env` fixed flags/wrapper +
> non-ambient `--probe-mode --probe-root` probe channel, split deterministic
> Python gate vs optional real probe, recursive `.agents/memorys/**` mirror,
> sync->memory-index governance runbook/governance doc + fastembed cache/offline
> note, read-only freshness status, adapted `memory-curation` skill/TRIGGERS
> with attribution/description triggers, always-on minimal write rules + budget
> trim/regeneration, separate memory trial record, and ADR-0046-floor
> measurement policy.
> [`device-lifecycle/PLAN.md`](./device-lifecycle/PLAN.md) is **adjudicated
> 2026-12-30 (22/22 user-adjudicated one by one after live primary-source
> research, a first 5-role expert panel review and a second 5-role re-review;
> rulings 17-19 resolve first-panel Blocking/High gaps; rulings 20-22 resolve
> re-review gaps: profile `sdk_root`/`developer_dir` fields, host-lease-only
> serialization (scheduler changes dropped), Android erase boot-wipe-stop
> contract; ruling 16 adds target-scoped TUI device selection and the
> build->install->launch flow); single plan, multi-phase P1-P4; implementation
> started 2026-12-30 (P1 in progress)**:
> local-host device face over official Android/Apple CLI tools, closed
> `[devices.<id>]`/`[targets.<id>.device]` config, `device` namespace
> (`list`/`start`/`stop`/`install`/`run`/`stop-app`), strict plan/frozen/confirm
> tiers, per-UID host lock with hashed filenames + detached spawn/raw-log
> exemption, explicit artifact kind mapping/`.app` bundle bounds + env/SDK
> binding, bounded/sanitized native output, exit-code/events-schema alignment,
> fake-tool strict-gate tests with optional real lanes; P2 logs/uninstall/forward
> + TUI device UX/`Change device`/`Run on device`; P3 create/delete/erase
> (Android boot-wipe-stop)/pair/connect plus `doctor --devices` signing
> readiness; P4 trigger-gated ecosystem; no code/schema/CLI changes yet, no
> push/release claim.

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
| [Repeatable Install Lifecycle and Dependency Examples Consolidation](./install-lifecycle/PLAN.md) | **Implemented locally 2026-12-28** (D99 5/5 + follow-up 5/5 + F5 code-name correction A; dependency-example 6/6 from 2026-12-25; 794 workspace tests; N50-N60 red/green; 16 action cells default pixi; one real provider smoke item blocked) | Shared managed install ledger/transaction for CMake+bundle, interactive confirm/`--replace`/TUI preflight modal, shared `POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED` diagnostic, process/JS boundary, clean build-only; single `examples/dependencies/` workspace with `vcpkg_smoke`/`conan_smoke`, shared Pixi env, selector smoke, live/historical paths; install defaults remain disabled for `vcpkg_smoke`/`conan_smoke` | Evidence in [`../governance/install-lifecycle-evidence.md`](../governance/install-lifecycle-evidence.md); real vcpkg/Conan install smoke environment-blocked; no push/release |
| [Rust-Core Multi-Language Bindings Example and Web UI](./bindings-example/PLAN.md) | **Base scope + H1/R13 + post-H1 12 rulings implemented and verified locally 2026-12-29** (D100; 804 tests; 136 PASS smoke cells; N63-N109 red/green) | New `examples/bindings/` workspace: C++ utility -> Rust core C ABI -> C/C++/Python/C#/JS-TS Node bindings/examples + zero-dependency browser TS/JS web UI through local Node HTTP bridge; per-target install actions + four thin combination group tasks; lean/core-split staging, SDK CMake/pkg-config/SONAME/`$ORIGIN` contract, legacy-only `clean-staging-root` with TUI confirmation, additive describe/TUI install metadata, per-ecosystem release aggregate with manifest/checksums/licenses/SBOM | Evidence in [`../governance/bindings-example-evidence.md`](../governance/bindings-example-evidence.md); R1 clean planning fix; explicit typed needs, generated lockfiles, honest smoke/browser verification; no push/release |
| [Parallel Build Resource Model](./parallel-build/PLAN.md) | **Implemented locally 2026-12-29** (adjudicated 4/4 + follow-up 4/4 + Pre-T4 1/1; evidence `docs/governance/parallel-build-evidence.md`; 822 tests; real smoke 11/11 PASS; full N110-N127 mutation campaign/runtime old-tool probe remain limits) (D101 4/4 + D101 addendum 1 4/4 user-adjudicated one by one) | One shared CPU job budget (`--jobs auto` = 2/3 effective CPUs), outer `--workers`, shared FIFO jobserver/leaf token accounting, conservative memory admission guard, typed `[parallel]` excluded from resolution lock digest, deterministic plan policy vs runtime display, TUI status/Details and session-only `Parallel settings` modal; revised test/gate coverage includes lower-bound concurrency checks, fallback policy, adapter×verb eligibility, exact gate artifacts and N110-N127 | Implementation in [`parallel-build/PLAN.md`](./parallel-build/PLAN.md) and evidence [`../governance/parallel-build-evidence.md`](../governance/parallel-build-evidence.md); no push/release |
| [Logging Presentation and All-Example Log Contract](./logging-contract/PLAN.md) | **Implemented locally 2026-12-27** (D98, 4/4 + link/timestamp extension 3/3 + follow-up cleanup/layout/live-output 3/3 user-adjudicated one by one; N28-N40 red/green observed; F1/F2 implemented locally 2026-12-27 with N41-N49 red/green; local-only) | Shared `Event -> LogRecord -> text/style` severity/timestamp projection (warning yellow not red, explicit no-color severity, release warnings visible, full UTC dates), structured in-TUI links with keyboard/hit-region/safe-fs rules and Cargo/rustc span locations via `detail.location`, declarative all-example/target/action hermetic log contract matrix with normalized goldens/coverage guard, optional real-tool smoke with explicit blocked policy; follow-up tasks F1/F2: inline links/no duplicate paths, task-block indentation, live `taskLog` streaming via adapter wiring to existing streaming runner seam, keep full UTC timestamps; L1-L5 tasks, N28-N40 negative proofs, N41-N49 follow-up proofs; F2 explicit `BuildAdapter` streaming method with raw-byte callback, external-command coverage boundary, per-task/stream canonical golden normalization, F1 structured link segments, automated test names and follow-up verification matrix + N41-N49; F1/F2 landed locally with N41-N49 red/green | Implemented locally 2026-12-27; evidence `docs/governance/logging-contract-evidence.md`; real tools/root legacy state remain honest `BLOCKED`; parallel `--jobs>1`/`--keep-going` precomputed runs stay end-of-task; no push/release |
| [Target Action Model, TUI State, and Audit Remediation](./target-actions/PLAN.md) | **Core action model implemented locally 2026-12-25; TUI state + audit remediation + example/action follow-up F1-F5 implemented locally 2026-12-27** | Shared action graph/prerequisites, configure, test, pack/SDK/install/deploy/run/clean, capability display, controlled JS actions, typed action config, SDK bundle composition; per-action TUI state and P0/P1 audit fixes; F1-F5 tutorial SDK/install-prefix/Cargo-clean/skipped-events/Rust-pack follow-ups; final N1-N21 negative-proof campaign + blocked external smoke follow-ups | Design in [`target-actions/DESIGN.md`](./target-actions/DESIGN.md); consolidated plan in [`target-actions/PLAN.md`](./target-actions/PLAN.md); evidence in [`../governance/target-actions-evidence.md`](../governance/target-actions-evidence.md); F1-F5 N22-N26 observed red/green |
| D79 Front Door (`polyorch.sh cli\|tui`) | **Completed** (no separate `PLAN.md`) | Thin self-host wrapper with static `-h`, binary lookup, exec passthrough | Prerequisite for `./polyorch.sh tui`; recorded in `.agents/memorys/decisions.md` D79 and committed as `4652643` |
| [AgentsKit Governance Refactor](./agentskit-governance-refactor/PLAN.md) | **Completed** (22/22 steps) | Governance migration onto pinned AgentsKit submodule | Historical/implemented governance record; independent of product TUI/examples |
| [AgentsKit Upstream Feedback and Optimization](./agentskit-upstream-feedback/PLAN.md) | **Adjudicated 2026-12-29; revised after review 2026-12-29; Tasks 1-6 local commits landed; push/pin pending authorization** (7/7 user-adjudicated one by one, all A) | Upstream AgentsKit feedback: root-doc ownership/budgets, adapter field-loss diagnostics, optional structured memory, skill trigger/reference checks, rule reference and mount/MCP locks, lightweight role/team/generated checks plus templates, PolyOrch pilot rollout | Plan in [`agentskit-upstream-feedback/PLAN.md`](./agentskit-upstream-feedback/PLAN.md); local commits only; no upstream push/release; each upstream batch needs separate authorization |
| [MCP Usage Status and Watch CLI](./mcp-usage-cli/PLAN.md) | **Adjudicated 2026-12-30 (24/24 user-adjudicated one by one); revised after first expert-panel review and second expert-panel re-review; implemented in local commits 2026-12-30 (no push/pin bump)** | Read-only `mcp usage` (usage-only schema 1) with opt-in snapshot watch (30s default/min 5s, in-place redraw, hybrid error classification, POSIX-only watch); AgentsKit upstream owns `agents-kit mcp usage`, `scripts/agents/mcp_cli.py` thin-forwards `./polyorch.sh mcp usage` with signal/TTY-transparent exec chain, explicit `--repo` override, TOCTOU-safe cache integrity/private temp/subprocess/env/P-mode/`--db`/argparse error protocol/source-synced error+warning codes/help/test-matrix/security hardening frozen | Plan in [`mcp-usage-cli/PLAN.md`](./mcp-usage-cli/PLAN.md); push/pin bump needs separate authorization |
| [Proactive Memory MCP Use and Governance Alignment](./memory-mcp-proactive-use/PLAN.md) | **Adjudicated 2026-12-30 (30/30 user-adjudicated one by one: 9 initial + 5 post-second-panel + 1 freshness follow-up + 5 post-third-panel + 6 post-first-re-review + 4 final-re-review); final re-review 4/4 approve; implemented locally 2026-12-30 (local commits, local pin carry, no upstream push)** | Evidence-grounded diagnosis (activation smoke baseline, pre-existing pin drift/dirty worktree/isolation); always-on minimal write/secret/append-only rules + routing row; backend-aware upstream descriptor API + PolyOrch machine policy JSON; canonical direct-write scope basic-memory + ownership addendum; exact basic-memory 1.1.0 pin + 11-tool allowlist; forced quiet/no-write/local-only env flags + literal Linux allowlist + Pixi `task.env` fixed flags/wrapper + non-ambient `--probe-mode --probe-root` probe channel; deterministic Python gate vs optional real search-only/text probe + hidden-write rejection/version drift; recursive `.agents/memorys/**/*.md` mirror; README + governance runbook + docs map + sync->memory-index hints + fastembed offline policy; read-only freshness status; adapted `memory-curation` attribution/description triggers + `skills-links --self-test`; budget trim + context-budget regeneration; separate memory trial record linked to untouched ADR-0046 rollout record; no call-count CI gate; prerequisite mcp-usage commit ordering + clean-clone strict expectations; tracked upstream generic wrapper follow-up | Plan in [`memory-mcp-proactive-use/PLAN.md`](./memory-mcp-proactive-use/PLAN.md); evidence in [`memory-mcp-proactive-evidence.md`](../governance/memory-mcp-proactive-evidence.md); upstream push/pin publication needs separate authorization |
| [Device and Simulator Lifecycle](./device-lifecycle/PLAN.md) | **Adjudicated 2026-12-30 (22/22 user-adjudicated one by one; two 5-role panel rounds remediated in plan: 1st 5/5 findings addressed, 2nd 5/5 re-review Approve with findings addressed); single plan, multi-phase P1-P4; implementation started 2026-12-30 (P1 in progress)** | Built-in device face over official Android/Apple CLI tools; closed `[devices.<id>]` + `[targets.<id>.device]` config with profile `env` binding, optional `sdk_root`/`developer_dir`, typed artifact `{kind, verb, ref}` (APK→`android-apk`, `.app`→`ios-app` bundle bounds), `device` namespace (`list`/`start`/`stop`/`install`/`run`/`stop-app`); static plan/dry-run, `--frozen` rejection, confirmation gates, per-UID host advisory lock with `sha256(identity)` filenames + detached spawn raw-log exemption/no PDEATHSIG, bounded/sanitized parsing with overflow fail-closed, closed selector/provision grammars, aligned exit matrix + events schema (`kind:"device"`, valid task ids, planDigest), diagnostics DEVICE area tooling, query/events/provenance JSON shapes and run-record layout; P2 logs/uninstall/forward + TUI device UX (target-scoped session selection, `Change device`, static-only compatibility filtering, `Run on device` build->install->launch, all existing target actions preserved, F5/Ctrl-R/palette refresh scoping, existing confirm + revalidation + `--confirm`, TUI `device pair` disabled CLI-only, state×action matrix); P3 create/delete/erase (Android boot-wipe-stop)/pair/connect (interactive default + explicit `--pair-code-stdin`) + `doctor --devices` signing readiness; P4 trigger-gated ecosystem; strict gate = workspace tests + `check.sh --strict` deterministic fake-tool tests, optional real lanes | Plan in [`device-lifecycle/PLAN.md`](./device-lifecycle/PLAN.md); no code/schema/CLI changes yet; implementation requires separate authorization; no commit/push/release claim |
| [AgentsKit Absorption](./agentskit-absorption/PLAN.md) | **Implemented locally 2026-12-31 (P1-P5/P5-6; adjudicated 6/6 + panel review + 8/8; upstream 11 local commits unpushed, pin `b8826d1` carry)** | Full absorption of PolyOrch agent-governance mechanisms into AgentsKit: baseline file/leg/caller inventory, thin wrapper/forwarding host with CLI contract, offline fail-closed read commands, write-or-`--fetch` submodule init with real-path pin check, staged transport and test-only override, P1-P5 phases (plumbing/agents forwarding, read-only checks, rendering/generation, memory mechanics, split MCP lifecycle), per-item seven-step closed loop, acceptance matrix with evidence file, rollback; supersedes D66 ruling 3 and extends the upstream-feedback plan | Plan in [`agentskit-absorption/PLAN.md`](./agentskit-absorption/PLAN.md); evidence in [`../governance/agentskit-absorption-evidence.md`](../governance/agentskit-absorption-evidence.md); upstream/host push needs separate authorization |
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
