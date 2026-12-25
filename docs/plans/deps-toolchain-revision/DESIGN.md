# Dependency State Isolation and TUI Environment Switching Design (D95)

> **Status: user-adjudicated one by one on 2026-12-25; implemented locally
> 2026-12-25 (D95; evidence in
> [`../../governance/deps-toolchain-evidence.md`](../../governance/deps-toolchain-evidence.md)).**
> D95 revises D94 ([`../deps-toolchain/DESIGN.md`](../deps-toolchain/DESIGN.md)) for
> dependency state layout/fingerprints, materialization scope, and TUI session
> environment switching. D94 remains the historical record for managed vcpkg,
> Conan home isolation, `--toolchain`, `deps install`, doctor fields, and TUI
> Details/actions.

> **D96 qualification (2026-12-25, adjudicated 8/8 A, implemented locally in `18346c4`):**
> D96 ([`../local-state-architecture/DESIGN.md`](../local-state-architecture/DESIGN.md),
> [`../local-state-architecture/PLAN.md`](../local-state-architecture/PLAN.md))
> qualifies this plan for reuse/frozen completion markers, rebuild transaction
> and crash recovery (replacing the "staging + atomic replacement" wording with
> backup/journal/recovery), per-selected-env activation fingerprint scope,
> `.polyorch` state-path confinement, legacy ownership handling,
> system-toolchain cache isolation, v1 observability, and provider state-root /
> local-state ownership. D96 landed locally on 2026-12-25 and supersedes the
> D95 backup/atomic and fingerprint details described here; see
> [`../../governance/local-state-architecture-evidence.md`](../../governance/local-state-architecture-evidence.md).

## Scope

In scope:

- Dependency materialization state for vcpkg and Conan: prefixes, Conan homes,
  caches, build scratch directories, and local fingerprints.
- Target/task-scoped dependency materialization during execution while preserving
  `polyorch deps install` as explicit prewarm.
- `--locked` rebuilding of stale dependency state with staged atomic replacement;
  strict `--frozen` verification.
- TUI session-level environment switching linked to toolchain selection, plus an
  explicit reset action; no configuration writes.
- Tests, docs, evidence, and negative proofs for the above.

Out of scope:

- Config or lock schema changes; second dependency lockfiles; new dependencies.
- New provider semantics or native manifest translation into `polyorch.toml`.
- Combining vcpkg and Conan in one target/task binding.
- Managed Conan or automatic tool downloads under `--locked`/`--frozen`.
- `deps clean` / cache GC commands in v1 (documentation only).
- Platform runner expansion, push/public release/remote CI claims.

## Binding Decisions (D95)

| # | Decision | Ruling |
|---|---|---|
| A1 | Dependency state layout | Scope dependency prefixes, Conan homes, and vcpkg caches/scratch by `binding-id + toolchain-id`. Keep global managed tool cache separate. Record a local-only fingerprint; never put host paths/digests into the portable lock. |
| A2 | Stale state under modes | `default` rebuilds stale state; `--locked` may rebuild stale dependency state via staging plus atomic replacement while keeping the lock unchanged and never downloading managed tools; failure preserves old state; `--frozen` only verifies and fails on missing/mismatch. |
| A3 | Materialization scope | build/test/pack/run/clean materialize only dependency bindings referenced by active plan nodes; shared bindings materialize once. `deps install` without ids prewarms all configured `[deps.*]`; optional ids narrow it. |
| A4 | Provider relationship | Keep one provider per binding and one deps binding per target/task; separate vcpkg/Conan bindings may coexist in a workspace; mixed providers per target deferred; native manifests/locks remain authoritative. |
| A5 | TUI session switching | `Activate <env-id>` sets a session-only linked override (`--env <id>` and `--toolchain <id>`); effective precedence is session override > CLI startup flags > config defaults; no config writes; running actions disable switching; exit restores startup default; `Reset to default` clears an active session override. |
| A6 | Cleanup | v1 adds no `deps clean`/GC command; docs enumerate safe regenerable paths and require stopping active runs first; `polyorch tool remove` remains the global tool cleanup surface. |

## State Layout and Fingerprints (A1)

### Workspace and global layout

```text
.polyorch/
  deps/
    <provider>/<binding-id>/<toolchain-id>/...
  conan-home/
    <binding-id>/<toolchain-id>/
  cache/
    vcpkg/
      <binding-id>/<toolchain-id>/
        downloads/
        binary-cache/
        buildtrees/
        packages/
  env-activation/
  runs/<run-id>/
  local-state.json
```

- `<toolchain-id>` is the effective dependency toolchain binding id after
  `--toolchain`/TUI override resolution; validate it as a config binding id.
- The global managed tool cache (`POLYORCH_CACHE_DIR`/XDG cache `tools/`) remains
  outside the workspace and is not rewritten by dependency materialization.
- Existing old-layout directories under `.polyorch/deps/<provider>/<binding-id>`
  and `.polyorch/conan-home/<binding-id>` are treated as legacy/unrecognized state.
  No automatic deletion of user data; default/locked build the new layout; frozen
  requires the new layout. Docs note that legacy directories may be removed
  manually.

### Local fingerprint

Store additive dependency state records in `.polyorch/local-state.json` and
provenance; the portable `polyorch.lock` shape remains unchanged. Fingerprint
inputs:

- provider, binding id, effective toolchain id;
- manifest digest, lockfile/profile digest where applicable, triplet;
- provider executable source/version identity (host path/digest local only);
- environment activation snapshot/digest for the selected toolchain env where
  available;
- materialization layout version.

Host paths and executable digests remain local-state/provenance only. Fingerprint
mismatch means the dependency state for that binding+toolchain is stale and must
not be reused as valid.

### Provider-specific rules

- vcpkg installs into the binding+toolchain prefix; its downloads, binary cache,
  buildtrees, and packages roots stay under the workspace binding+toolchain cache.
  Pass explicit `--x-buildtrees-root` and `--x-packages-root` (and downloads/binary
  cache env as today) so runtime builds never write under the managed tool root.
  Keep the managed tool snapshot digest immutable.
- Conan uses one `CONAN_HOME` per binding+toolchain, rejects symlink homes, and
  never reads ambient `~/.conan2` or host `CONAN_HOME`. The default home is
  `.polyorch/conan-home/<binding-id>/<toolchain-id>`; explicit workspace-relative
  `deps.<id>.conan_home` is a base directory and resolves to
  `<conan_home>/<toolchain-id>` (the old single-toolchain explicit path is legacy
  state and is not reused across toolchains). Generated profile records include the
  toolchain/fingerprint context; changing toolchain invalidates the generated
  profile under default/locked and fails verification under frozen. Explicit
  `profile` still takes priority. Local-state records (`depsTools`, `conanProfiles`,
  dependency state) are keyed by `(provider, binding-id, toolchain-id)`; legacy
  entries without a toolchain key are preserved but ignored for verification, and
  unrelated local-state fields are preserved.
- vcpkg upstream common options document default `buildtrees/` and `packages/`
  under the vcpkg root and the experimental `--x-buildtrees-root` /
  `--x-packages-root` overrides (Microsoft Learn, checked 2026-12-25).
- Conan documents that the package cache in `CONAN_HOME` is not concurrent and
  that separate homes are required for parallel tasks; auto-detected profiles can
  vary, so production should prefer explicit profiles (docs.conan.io 2.35.0,
  checked 2026-12-25).

## Mode Matrix (A2)

| Situation | default | --locked | --frozen |
|---|---|---|---|
| Lock identity mismatch | fail (existing behavior) | fail; never modifies lock | fail |
| State missing | materialize | materialize within locked rules | fail verify-only |
| Fingerprint mismatch | rebuild | rebuild via staging + atomic replacement; preserve old on failure | fail verify-only |
| Managed tool missing | ensure from pinned catalog | fail `POLYORCH_TOOL_MISSING`, no download | fail verify-only |
| Locked package download | allowed by existing locked rules | allowed only as existing locked rules permit | forbidden |
| Ambient host state | never implicit | never implicit | never implicit |

`--locked` never rewrites `polyorch.lock` and never auto-installs a missing managed
tool. Staging may be a sibling private directory; publish only after provider
materialization and verification succeed, then atomically replace the old
binding+toolchain state. Failure leaves old state intact and removes temp state.

## Materialization Scope and Target Sharing (A3, A4)

- Execution commands (`build`, `test`, `pack`, `run`, `clean`) compute the set of
  deps binding ids referenced by active plan nodes (target/task bindings), dedupe
  and iterate deterministically. Unreferenced `[deps.*]` are not materialized,
  logged, or allowed to fail the run. The active env binding set is recomputed from
  the same scope: target/task env bindings of active plan nodes plus toolchain env
  bindings of the referenced deps only; unreferenced dependency toolchain envs are
  not materialized or verified.
- `polyorch deps install` with no ids materializes all configured `[deps.*]`
  (explicit prewarm). With ids it processes only those bindings and only the
  toolchain env bindings they reference (plus target/task env bindings needed by
  those providers).
- Multiple targets sharing the same binding share one materialization per run and
  receive that binding's contribution env. Each target only receives env from its
  own resolved deps binding.
- `needs = ["target:..."]` expresses ordering/artifact handoff only; it does not
  propagate another target's deps env or binding.
- No mixed vcpkg+Conan binding per target in this revision. Separate bindings may
  coexist for different targets/tasks.
- Provider event tasks keep ids `env-<id>` and `deps-<id>` and stream live logs as
  today; only selected dependencies appear in an execution event stream.

## TUI Session Environment Switching (A5)

- App state holds optional session env/toolchain override. Effective flags resolve
  as: session override > CLI startup flags (`--env`/`--toolchain`) > config
  defaults.
- On an Environment node, `Activate <env-id>` sets both effective env and effective
  deps toolchain to `<env-id>`. It never writes `polyorch.toml` or lockfiles.
- Startup defaults are the effective CLI startup flags (`--env`, `--toolchain`)
  falling back to config defaults. If `Activate` selects an id equal to both
  startup env and startup toolchain defaults, the session override is cleared
  instead of storing a redundant equal-value override (no override marker, no Reset
  needed). Otherwise the session override is set.
- Activation and reset are disabled while an execution runs and affect only
  subsequent actions. On activation/reset, refresh list/graph/doctor queries with
  effective flags so active markers, target env, deps toolchain, hints, and tool
  paths match what the next child command will receive.
- `env.reset` is available on Environment nodes and enabled while an explicit
  session override exists; it clears the session override and restores startup
  flags (if any) or config defaults, consistent with exiting the TUI. It is
  disabled/hidden when no override exists.
- Details show effective values and a session/override marker where applicable.
  After refresh, doctor hints surfaced from the selected env remain visible so a
  linked switch to an env lacking provider tools is explained before the next
  action. Switching does not itself materialize dependencies or touch
  network/tools.
- Cell values and error text stay sanitized; PTY tests assert terminal restoration,
  live refresh, linked env+toolchain behavior, run gating, and reset behavior.

## Diagnostics and Observability

- Preserve existing provider diagnostics and task event shapes.
- Add a stable diagnostic for stale dependency materialization (for example
  fingerprint mismatch/rebuild requirement) through the diagnostics registry and
  fixtures when implementation introduces it.
- Logs explain rebuild causes (fingerprint mismatch, toolchain change) and mode
  limits without exposing secrets; host paths/digests stay in local-state and
  provenance.

## Cleanup (A6)

- No new cleanup command in v1. Docs state that `.polyorch/deps`,
  `.polyorch/conan-home`, `.polyorch/cache`, and `.polyorch/env-activation` are
  regenerable local state; stop active runs before manual removal. `polyorch tool`
  remains the managed tool store cleanup surface.

## External Sources (checked 2026-12-25)

- vcpkg common command options (buildtrees/packages defaults and experimental root
  flags): <https://learn.microsoft.com/en-us/vcpkg/commands/common-options>
- vcpkg binary caching configuration: <https://learn.microsoft.com/en-us/vcpkg/users/binarycaching>
- Conan environment variables (`CONAN_HOME`, non-concurrent cache):
  <https://docs.conan.io/2/reference/environment.html>
- Conan guidelines (cache concurrency and explicit profiles):
  <https://docs.conan.io/2/knowledge/guidelines.html>
- Cargo build cache (artifact/intermediate separation) and `--locked` semantics:
  <https://doc.rust-lang.org/cargo/reference/build-cache.html>,
  <https://doc.rust-lang.org/cargo/commands/cargo-build.html>
- Pixi lockfile/locked vs installed prefix separation:
  <https://pixi.prefix.dev/latest/workspace/lock_file/>
- uv locked/frozen semantics:
  <https://docs.astral.sh/uv/concepts/projects/sync/>

## Acceptance Summary

See [`./PLAN.md`](./PLAN.md) for tasks, exact test matrix, migration matrix, and
negative proofs. No implementation is authorized by this design document alone.
