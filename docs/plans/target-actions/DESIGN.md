# Target Action Model Design

> **Status: adjudicated 2026-12-25 (11/11 user-adjudicated one by one);
> implemented locally 2026-12-25.** This document records the binding direction
> for the target action model and is written back from the adjudication
> walkthrough. See [`./PLAN.md`](./PLAN.md) for implementation phases, open
> items, and verification, and
> [`../../governance/target-actions-evidence.md`](../../governance/target-actions-evidence.md)
> for evidence and honest limits; 2026-12-27 TUI action-state and audit-remediation
> follow-ups are planned in [`./PLAN.md`](./PLAN.md) Phase B/C.
>
> No push, public tag/release, or remote CI claim is made by this design.

## Scope

In scope:

- One shared action graph and prerequisite mechanism for `configure`, `build`,
  `test`, `pack`, `run`, `clean`, `install`, and `deploy`.
- Controlled embedded JS action extension (QuickJS runtime with explicitly
  granted process capability) alongside native adapters and external plugins.
- Capability-gated action display and invocation (supported/disabled/unknown).
- Unified `pack` SDK/package output into a specified directory, including
  target artifacts, dependencies, relocatable CMake/pkg-config metadata,
  manifest, and third-party consumer validation.
- `install` as local prefix/root materialization and `deploy` as explicit
  external publish/push with secret/network safeguards.
- Standardized `run` prerequisites, runtime environment, and CLI `--`
  argument forwarding.
- Ownership-scoped `clean` without provider materialization or accidental
  deletion of shared/user outputs.
- Closed typed TOML action declarations/bindings and per-action options.
- Configurable SDK bundle composition (`merged` / `isolated` / `auto`) across
  multiple targets, binaries/libraries, and different env/toolchain bindings.

Out of scope / deferred:

- Implementing a new archive/package manager or reimplementing vcpkg/Conan
  export semantics in core.
- Per-test normalized result parsing (native report artifacts pass through;
  per-case protocol deferred).
- Destructive repository/state GC and scoped clean modes.
- External deploy backends beyond adapter/JS-action capability declarations.
- Release channels, credentials rotation infrastructure, and remote CI runner
  provisioning.

## Binding Adjudications (2026-12-25, user-adjudicated one by one)

| # | Decision | Ruling |
|---|---|---|
| 1 | JS action extension | **Controlled embedded JS action extension (B)**: action scripts may declare/override actions and call native tools through capability-gated host API (`polyorch.process` etc.); explicit permissions, clean env, argv-based (no shell), limits/cancel/redaction, declared outputs. Trusted project code, not an OS sandbox; `--frozen` only guarantees PolyOrch-layer no-network/no-lock writes. External process plugins remain for non-embedded extensions. |
| 2 | `configure` and prerequisites | **Explicit `configure` action + automatic prerequisite resolution (B, revised)**: all actions share one action graph; `build`/`test`/`pack`/`run` auto-expand declared prerequisites; clicks/commands stay one-step; provider env/deps materialization is an automatic visible prerequisite phase (default/locked reuse or materialize per D96; frozen verify-only); configure is no longer hidden inside adapter run logic. |
| 3 | `test` completeness | **Native test authority + prerequisite chain + native report passthrough (A)**: no core per-case parser now; adapters may pass through native JUnit/TRX/etc. report artifacts; current run/task-level `--test-report junit` remains until an extensible test-result protocol is separately ruled. |
| 4 | Capability differences | **Hybrid display (C)**: Details action bar, expanded Actions, and Action Palette keep all standard/declared actions; unsupported ones are disabled with explicit reason; unknown capability is disabled with refresh/retry; contextual footer/compact hints show only enabled applicable actions; `describe` exposes supported verbs/prerequisites/reasons; JS/custom actions are listed dynamically. |
| 5 | `pack` action | **Upgrade existing `pack` (A)**: unified specified output directory; CMake `pack` produces a complete self-contained SDK directory with native install/export/.pc and dependencies; other ecosystems keep native package formats in the requested output directory; JS/custom pack actions allowed under the same action contract. |
| 6 | `install` / `deploy` boundary | **Both first-class, capability-gated actions (A)**: `install` materializes packed artifact into an explicit local prefix/root without network/publish; `deploy` performs explicit external publish/push with explicit secrets/env allowlist, confirmation, dry-run, no implicit trigger, and always rejected under `--frozen`. Default graph: `pack -> install` and `pack -> deploy` (adapter/action may declare overrides). Existing `env install`/`deps install` remain provider materialization commands, not target install. |
| 7 | `run` completeness | **Standard run contract (A)**: adapter/action-declared prerequisites (typically `configure? -> build? -> run`); clean selected provider env/platform defaults; runtime library paths primarily native (RPATH/output layout) with explicit adapter/provider contributions; CLI `polyorch run target:<id> -- <args...>` forwards args verbatim; TUI uses configured defaults (no arbitrary shell args); exit/timeout/cancel/log/redaction preserved; unsupported run disabled with reason. |
| 8 | `clean` semantics | **Ownership-scoped clean (A)**: independent inverse action with no env/deps/configure/build/pack/install/deploy prerequisites and no provider materialization; removes only adapter/action-declared or derived owned build/staging outputs via confined fs; never source, manifests/locks, `.polyorch/deps`, cache, env state, runs/logs, or user-specified pack/install/deploy destinations; `plan`/`--dry-run` previews paths/sizes; TUI confirmation; idempotent no-op. Process/JS custom clean follows the same declaration/confirmation rules. |
| 9 | Config schema | **Closed typed TOML action declarations and bindings (A)**: add typed `[actions.<id>]` declarations (JS runtime/script/permissions/inputs/outputs/requires) and explicit target action bindings/options; standard action options are typed closed fields (no free-form metadata/raw flags/secret values); CLI overrides config defaults; unknown/circular/conflicting configuration fails in config validation; action scripts/config enter lock input digests and frozen verification; existing `tasks` and `plugins` remain separate with documented boundaries. |
| 10 | SDK layout and dependency packaging | **Standard prefix + provider-native dependency export + validation (A)**: target provides native install(EXPORT)/headers/.pc; dependencies exported/deployed by provider-native mechanisms (vcpkg export/prefix, Conan full_deploy/CMakeDeps etc., future provider export hooks); package metadata must be relocatable and free of workspace/`.polyorch`/provider-home absolute paths; collisions fail closed; manifest and licenses included; validate with standalone CMake + pkg-config consumers after relocating the output directory. PolyOrch orchestrates/validates, does not reimplement package formats. |
| 11 | SDK bundle composition | **First-class typed bundle composition (A)**: single-target pack stays default SDK; add `[bundles.<id>]` with typed member list, layout (`merged` / `isolated` / `auto`), optional per-member `slot`/`dest`, and out-dir/config default with CLI override; members inherit their own env/deps/toolchain (mixed pixi/system allowed but system/non-hermetic status recorded as external in manifest); shared deps dedupe only when identical; conflicts fail or isolate by layout; root CMake/pkg-config entry points expose unambiguous targets; non-standard layouts may use JS actions; `pack`/`install`/`deploy` can target bundles. |

No-contest details:

- Diagnose unsupported actions consistently (`disabled` reason in TUI,
  stable diagnostic in CLI) and never fall back silently.
- Preserve existing provider materialization/event/provenance contracts and D96
  local-state ownership/confinement.
- Prefer native tool install/export/deploy commands over core reimplementation.
- All new external side effects (`install`, `deploy`, process-capable JS
  actions) require explicit action declaration/invocation and honest mode
  semantics.

## Action Graph Contract

All actions share one prerequisite model:

```text
env/deps provider prerequisite phase (auto; D96 reuse/frozen rules)
        |
        v
configure? -> build? -> test / pack / run
                                  |
                                  +--> install? (local prefix/root)
                                  +--> deploy?  (explicit external publish/push)

clean: independent inverse (no provider/configure/build prerequisites)
```

- Adapter/action capability metadata declares supported verbs and
  prerequisite edges; edges are exposed in `plan`/`describe`/TUI.
- Invoking a requested action expands and schedules its prerequisite DAG in
  topological order; independent prerequisites may run in parallel per the
  existing scheduler (`--jobs`, `--keep-going`).
- Prerequisite failure stops dependents; events/logs/provenance/exit codes are
  recorded per action node.
- `plan`/`--dry-run` render the graph and known commands/outputs without
  executing or writing state.
- State reuse should be keyed by effective target + action + selected
  env/toolchain/activation/dependency identity; configure invalidation must
  not reuse stale build caches after toolchain/env changes.
- `clean` must be excluded from the provider prerequisite phase. Target-level
  `needs` are build/test/pack/run/configure/install/deploy dependencies and are
  not attached to `clean` nodes by the planner (implemented 2026-12-28 with the
  bindings example R1 ruling); explicit clean action prerequisites still fail
  closed.

## JS Action Extension (Decision 1, 9)

- Configured as typed action declarations (`runtime = "js"`, workspace-relative
  `script`, explicit `permissions` such as `process`, declared
  inputs/outputs, prerequisite declarations).
- Embedded QuickJS remains the only bundled JS runtime; host process API is
  explicit, argv-based (no shell by default), workspace-controlled cwd, clean
  env from selected providers, bounded output, timeout/cancel process-tree
  handling, and secret redaction.
- Spawned native tools are trusted host processes with the user's privileges;
  `polyorch.fs` confinement does not constrain them. Do not claim OS sandbox.
- Script/config identity is included in portable lock inputs; `--frozen`
  verifies action-script/config presence and digests without PolyOrch
  network/download/install/environment/lock writes. A requested action may
  still execute the embedded JS runtime under `--frozen` (no download); its
  spawned child tools keep the documented host/network caveat, `plan`/
  `--dry-run` never execute the script, and `deploy` is always rejected under
  `--frozen`.
- Provider dependency export under `--frozen` must not invoke provider tools
  or network; it may only use already-verified state/pure copy or fail closed
  (finish this detail in the pack/provider task).
- Process-capable actions must be explicit; plain task scripts remain
  process-denied unless granted the capability.
- Exact JS ABI (exports/host function names/context shape) is an open
  implementation-design item.

## Packaging / SDK / Bundle Contract (Decisions 5, 10, 11)

- Single-target `pack` output is a standard prefix:
  `include/`, `lib/`, `bin/`, `lib/cmake/<pkg>/`, `lib/pkgconfig/*.pc`,
  `share/licenses/`, dependency payload roots, and `sdk-manifest.json`.
- Native project install rules (`install(TARGETS ... EXPORT ...)`,
  `configure_package_config_file`/version files, relocatable `.pc`) are
  required; missing install interface fails closed with actionable
  diagnostics.
- Provider export hooks are native: vcpkg export/installed prefix and Conan
  `full_deploy`/CMakeDeps/CMakeToolchain-style deployments are preferred;
  metadata must not contain workspace, `.polyorch`, provider home, or cache
  absolute paths.
- Validation is independent of the workspace: copy the produced directory to
  a fresh location, build CMake and pkg-config consumers against it, run
  shared-library binaries where applicable, and fail on residual absolute
  workspace/cache paths.
- Bundles are declared in closed typed TOML with members, layout
  (`merged`/`isolated`/`auto`), slots/paths, and output defaults; collision
  policy: identical content may dedupe, differing content fails or is isolated
  only when root consumer exposure remains unambiguous.
- Mixed env/toolchain bundles are allowed; manifest records per-member
  effective env/toolchain and external/non-hermetic dependencies. Do not claim
  a `system`-env bundle is fully self-contained.
- `pack`/`install`/`deploy` may target a bundle selector; bundle state reuse
  follows effective member identity.

## Open Design Details (not silently decided)

- Exact schema table/field/selector/CLI flag names and compatibility/version
  handling (`polyorch` requirement, config schema additive policy).
- JS action module ABI, host API signatures, permission enforcement details,
  and `plan`/`--dry-run` behavior for JS actions.
- Provider export specifics and failure modes for real vcpkg/Conan packages,
  especially missing `.pc` or non-relocatable upstream configs.
- Mixed pixi/system runtime closure and manifest fields for external libs;
  license collection rules.
- Bundle `auto` decision rules and root CMake/pkg-config wrapper generation.
- TUI action placement/shortcuts/confirmation wording for new verbs and JS
  custom actions.
- Whether/when to add scoped GC or normalized test result protocol.
