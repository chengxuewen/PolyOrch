# vcpkg/Conan Tooling and Toolchain Integration Design (D94 draft)

> Note: `examples/cpp-deps` was later renamed to `examples/dependencies/`; commands below preserve the original path.

> **Status: implemented locally 2026-12-25 (D94 Tasks 1-7; evidence in
> [`../../governance/deps-toolchain-evidence.md`](../../governance/deps-toolchain-evidence.md)).
> Historical design record; partially superseded by D95 below.**
>
> **Partially superseded by D95** for dependency state layout/fingerprints,
> materialization scope, and TUI session environment switching; see
> [`../deps-toolchain-revision/DESIGN.md`](../deps-toolchain-revision/DESIGN.md).
>
> Branch: `next`. No push, public release, or remote CI claim. Related:
> [`docs/plans/next-gen-orchestrator/PLAN.md`](../next-gen-orchestrator/PLAN.md),
> [`docs/derived/adapters.md`](../../derived/adapters.md),
> [`docs/derived/environment.md`](../../derived/environment.md),
> [`docs/derived/cli.md`](../../derived/cli.md).

## 1. Goal

Make vcpkg and Conan usable without hand-maintained host `PATH` setup while staying
explicit, reproducible, and confined:

- PolyOrch can install, initialize, verify, invoke, and remove a managed **vcpkg** tool
  bundle (`polyorch tool ...`).
- Conan runs from an explicit **system** or **Pixi** toolchain environment; PolyOrch
  manages a workspace-local `CONAN_HOME` and initialization/verification lifecycle.
- Every dependency binding declares its toolchain and provider executable source
  explicitly; there is no implicit fallback between system, Pixi, or managed tools.
- CLI and TUI make the effective toolchain, tool source, tool version, availability,
  and actionable hints visible and controllable.

Non-goals for this slice:

- No managed Conan wheel/Python runtime download (Pixi/conda or system provides Conan;
  optional uv/PyPI managed Conan can be a later additive catalog kind).
- No new package-manager semantics or second dependency lockfile: `vcpkg.json`,
  `conanfile.*`, `conan.lock`, profiles, and native ports remain authoritative.
- No arbitrary shell, ambient credential inheritance, or host-path leakage into the
  portable lock.
- No macOS/Windows real-tool support claim in this Linux x64 slice.

## 2. Current baseline and gaps

- Providers exist in `crates/polyorch-providers/src/{vcpkg,conan}.deps` with clean-env
  invocation, native manifest/lock validation, frozen verify-only, binding-scoped
  prefixes, and real-tool CMake smoke (`examples/cpp-deps`, `scripts/ci/test-deps-real.sh`).
- Tool resolution currently reads `ctx.env["PATH"]` or host `PATH`; `provider_context`
  has no env-binding activation, so `provider = "system"`/`"pixi"` does not select the
  vcpkg/Conan executable or its compiler/CMake/Ninja environment.
- `[deps.<id>]` has only `provider`, `manifest`, `lockfile`, `profile`, `triplet`;
  config schema v1 is closed, so additive optional fields require schema/golden/doc
  updates and an explicit ruling (D94).
- `polyorch tool` manages only `pixi`/`uv` single-executable archives
  (`crates/polyorch-cli/src/tool.rs`); catalog entries have one URL + SHA-256 and one
  executable name. A vcpkg bundle needs a ports/scripts repository snapshot plus the
  vcpkg-tool binary and root metadata.
- `doctor` checks vcpkg/conan only on host `PATH`; TUI Dependencies details show
  provider/manifest/lockfile/profile/triplet/active/hint but no toolchain, tool source,
  version, or managed/root/home state.

## 3. Adopted architecture decisions

### A1. Toolchain source: explicit env binding + invocation override

- `[deps.<id>] toolchain = "<env-binding-id>"` selects which `[env.<id>]` binding
  supplies the toolchain environment for that dependency provider (compiler, CMake,
  Ninja, and any tools present in the env). The referenced provider may be `system` or
  `pixi`; single binding, no provider fallback.
- `[defaults] toolchain = "<env-binding-id>"` (optional) supplies the default when a
  dep binding omits `toolchain`. Older configs with no `toolchain` retain legacy host
  `PATH` behavior (`system` host PATH).
- CLI `--toolchain <env-binding-id>` overrides `defaults.toolchain` and every
  `deps.<id>.toolchain` for one invocation. `--env <id>` remains the target/task env
  binding override; both flags may be combined to switch the whole workspace
  (`--env pixi --toolchain pixi`). Unknown ids exit 2 with
  `POLYORCH_CONFIG_UNKNOWN_ENV_BINDING`.
- The selected env is materialized before dependency providers run. Its env delta
  (`PATH`, activation variables, `CONAN_HOME`/`VCPKG_ROOT` when provided) is passed to
  the provider context; providers never silently fall back to host `PATH` when an
  explicit toolchain binding lacks the tool (`POLYORCH_TOOL_MISSING` with the binding
  id in detail/help).
- Targets/tasks continue to choose their own `env` binding. `doctor` reports a warning
  `toolchain differs from target env` when a target/task env and its deps toolchain
  differ; it does not rewrite either binding.

### A2. Provider executable source: explicit `tool` + exact version

- `[deps.<id>] tool = "system" | "toolchain" | "managed"` selects where the provider
  executable comes from:
  - `system`: host `PATH` (legacy behavior when omitted and no toolchain is set).
  - `toolchain`: the selected `toolchain` env binding's materialized `PATH` (default
    when `toolchain` is set and `tool` is omitted).
  - `managed`: PolyOrch's private pinned tool cache (`polyorch tool`).
- `tool_version = "<exact-version>"` is required iff `tool = "managed"` and rejected
  otherwise. No `latest`/online version resolution.
- Managed Conan is not in this slice; config with `provider = "conan"` +
  `tool = "managed"` fails validation with `POLYORCH_CONFIG_INVALID_VALUE` and a hint
  to use `toolchain` with a Pixi env or `system` (future uv/PyPI bundle is additive).
- Tool identity is recorded in provenance/local state; host paths are never written to
  the portable lock. Provider lock entries stay backward-compatible.

### A3. Managed vcpkg tool bundle

- The built-in catalog gains a bundle kind for `vcpkg@<version>` containing:
  - pinned upstream vcpkg repository snapshot (ports/scripts/triplets/versions/
    `.vcpkg-root`),
  - pinned `vcpkg-tool` executable for `linux-x64` with its official GitHub release
    URL and SHA-256 (and repo snapshot URL + SHA-256),
  - metadata (`tool.json`) with both digests, executable path/digest, version, and
    source identity.
- `polyorch tool install vcpkg@<version>` downloads/extracts both into the private
  cache with existing lock/atomic/archive/confinement rules; `list` reports bundle
  metadata; `verify` checks both digests offline; `remove` removes the bundle only in
  default mode. `--locked`/`--frozen` keep forbidding install/remove; missing managed
  tool under locked/frozen fails with `POLYORCH_TOOL_MISSING` and a hint to run
  `polyorch tool install vcpkg@<version>` in default mode.
- Default-mode `deps install`/execution auto-ensures a configured managed vcpkg bundle
  from the pinned catalog (explicit config opt-in, no implicit arbitrary download).
- `VCPKG_ROOT` resolution: selected toolchain env `VCPKG_ROOT` when explicitly set,
  otherwise nearest `.vcpkg-root` ancestor of the resolved executable, otherwise
  `<env-prefix>/share/vcpkg` when present; missing root fails
  `POLYORCH_PROVIDER_VCPKG_ROOT_MISSING`. The vcpkg native command receives
  `VCPKG_ROOT`; workspace cache dirs map `VCPKG_DOWNLOADS` and
  `VCPKG_DEFAULT_BINARY_CACHE` under `.polyorch/cache/vcpkg/<binding-id>/` unless the
  selected env supplies them.

### A4. Conan toolchain and workspace-local home

- Conan executable comes from `tool = "system" | "toolchain"` per A1/A2 (Pixi env
  supplies Python + conan + toolchain; system uses host PATH).
- `CONAN_HOME` defaults to workspace-local `.polyorch/conan-home/<binding-id>`;
  optional workspace-relative `conan_home = "<path>"` overrides the location. Ambient
  `~/.conan2` is never read implicitly. PolyOrch creates the private home on
  default/locked materialization.
- `profile` remains a workspace-relative native input when configured. If omitted,
  default/locked initialization runs `conan profile detect --force` into the
  workspace-local home once (using only the selected toolchain env), records its
  digest in `.polyorch/local-state.json` and provenance, and reuses it while unchanged;
  `--locked` refuses a missing/changed generated profile; `--frozen` requires the
  home, profile/toolchain output, and recorded digest to verify without invoking
  Conan or network.
- Provider command uses the selected toolchain env activation plus `CONAN_HOME`;
  existing `VCPKG_INSTALLED_DIR`, `CMAKE_PREFIX_PATH`, `CMAKE_TOOLCHAIN_FILE`, and
  binding-scoped output rules remain.

## 4. Lifecycle and switching (finalized CLI/TUI UX)

### 4.1 CLI commands

- `polyorch tool install|list|verify|remove`:
  - existing `pixi`/`uv` entries unchanged;
  - add `vcpkg` bundle install/list/verify/remove output fields
    (`kind: "bundle"`, `root`, `executable`, `executableSha256`, `catalogSha256`,
    `portsCommit`/`toolUrl`).
- `polyorch deps install [--locked|--frozen] [deps-id...]`:
  - prewarm/initialize selected deps (all referenced deps when no ids; unknown ids
    exit 2) using `runStarted`/`taskStarted`/`taskFinished`/`runFinished` NDJSON with
    command `deps-install`, mirroring `env install`;
  - default: ensure selected toolchain envs via existing env provider, auto-ensure
    managed vcpkg if configured, materialize deps, initialize Conan home/profile;
  - `--locked`: same materialization but never installs/updates managed tools
    (`POLYORCH_TOOL_MISSING` if absent);
  - `--frozen`: verify only (tool cache digest, env availability, vcpkg root/prefix,
    Conan home/profile/toolchain output), no tool invocation/network/writes;
  - failures exit 2 (validation/provider/tool) and never leave partial prefixes.
- `polyorch doctor` (query JSON) adds per-deps fields: `toolchain`, `toolSource`,
  `toolVersion`, `tool` (resolved name/version or `-`), `toolPath` when safe local
  diagnostic, `vcpkgRoot`/`conanHome` where applicable, and actionable `hint` values
  (`polyorch tool install vcpkg@<v>`, add tool to Pixi env, fix `VCPKG_ROOT`, etc.).
  Existing fields remain additive.
- `polyorch --toolchain <env-id>` flag is accepted for queries/execution/TUI and
  validated against `[env.*]`; unknown ids exit 2. It is not persisted to config.
- Existing `polyorch env install` remains the env-only prewarm path; `deps install`
  composes env toolchains and dependency providers.

Usage example:

```text
[defaults]
env = "pixi"
toolchain = "pixi"
exec = "host"

[env.system]
provider = "system"

[env.pixi]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[deps.fmt]
provider = "vcpkg"
manifest = "vcpkg.json"
triplet = "x64-linux"
toolchain = "pixi"
tool = "managed"
tool_version = "2026-11-30"

[deps.zlib]
provider = "conan"
manifest = "conanfile.py"
lockfile = "conan.lock"
profile = "conan-profile"
toolchain = "pixi"
```

Switching:

- Config switch: change `toolchain`/`defaults.toolchain` to `"system"` or `"pixi"`
  (both env bindings declared explicitly).
- One-off CLI switch: `polyorch build target:cpp --env pixi --toolchain pixi` or
  `polyorch deps install --toolchain system`.
- TUI launch switch: `polyorch tui --env pixi --toolchain pixi`; effective values are
  displayed in Details and doctor hints.

### 4.2 TUI behavior

- Dependencies node Details show additional read-only lines:
  - `toolchain: <id> (<provider>)` or `toolchain: - (host PATH)` plus `(override)` when
    `--toolchain` differs; `tool source: managed|toolchain|system`;
  - `tool: <vcpkg|conan> <version-or-status>`; `tool version: ...` for managed;
  - `vcpkg root: ...` / `conan home: ...` (workspace-relative or `-`);
  - existing `status`, `provider`, `manifest`, `lockfile`, `profile`, `triplet`,
    `active`, `hint`.
- Environment node Details keep existing provider/prefix/active lines and add
  `used by deps: <ids>` when referenced by toolchains.
- Target/task Details keep resolved `deps: <id> (<provider>)` and add
  `deps toolchain: <id> (<provider>)`; mismatch with target env appears as a doctor
  hint, not an error.
- Action Palette / Dependencies detail action bar adds `Install deps` (`deps.install`)
  for the selected dependency binding: runs `polyorch deps install <id>` through the
  existing TUI execution/stream/cancel/log path with the execution disabled gate;
  `Verify deps` (`deps.verify`) runs the frozen verification path without writes.
  TUI remains read-only for config edits; switching is via config or `--env`/
  `--toolchain` launch flags (in-session config editing stays out of scope).
- Tiny/narrow layouts use existing wrapping/compact conventions; all new lines are
  sanitized and width-wrapped.

## 5. Schema, lock, diagnostics, security

- Config schema v1 additive optional fields: `defaults.toolchain`; `deps.<id>`:
  `toolchain`, `tool`, `tool_version`, `conan_home`. Validation rejects unknown env
  refs, invalid ids/paths, `tool_version` without `managed`, `tool = "managed"` with
  Conan, relative/escaping `conan_home`, and multiple providers.
- Lock schema shape stays unchanged; config digest covers new fields; host paths and
  executable digests stay in local-state/provenance (`local-state.json` additive
  `depsTools`/`conanProfiles` records). Schema freeze golden updated for config schema
  hash only.
- Diagnostics additions only where no existing code fits:
  `POLYORCH_CONFIG_UNKNOWN_ENV_BINDING`, `POLYORCH_PROVIDER_VCPKG_ROOT_MISSING`,
  `POLYORCH_PROVIDER_CONAN_HOME_INVALID`; reuse `POLYORCH_TOOL_MISSING`,
  `POLYORCH_TOOL_VERSION_MISMATCH`, `POLYORCH_TOOL_INSTALL_FORBIDDEN`,
  `POLYORCH_CONFIG_INVALID_VALUE`, `POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED`.
  Registry + samples/coverage/generated docs updated.
- No new dependencies; archive extraction uses existing `FsRoot`/`extract_tar_gz`
  limits; no shell; clean env; no ambient credentials; lock/frozen boundaries preserved.

## 6. Acceptance criteria

- A fresh tutorial-style example using a Pixi toolchain env with Conan (from Pixi) and
  managed vcpkg builds both CMake targets via CLI and shows diagnostics in TUI.
- Switching `--toolchain system` to `--toolchain pixi` changes tool resolution
  strictly, with no fallback when the selected env lacks the tool.
- Managed vcpkg install/verify/remove is digest-checked, private-cache, atomic, and
  refuses locked/frozen mutations.
- `deps install` default/locked/frozen matrix passes; TUI Dependencies shows accurate
  toolchain/source/tool/root/home/hint and Install/Verify actions obey execution gate.
- Negative proofs: removing toolchain strictness, managed version validation, vcpkg
  root derivation, Conan home isolation, frozen verification gate, and TUI action
  enablement each turn the owning test red and restore green.

## 7. Resolved CLI/TUI walkthrough (2026-12-25: A/A/A)

1. **A — TUI switching stays read-only:** TUI displays effective env/toolchain with
   `(override)` markers; switching is via config or `--env`/`--toolchain` launch flags.
   No in-session selector or config writes.
2. **A — TUI action scope:** expose `deps.install` and `deps.verify` only on
   Dependencies; global managed-tool `polyorch tool install/remove/list/verify` stays
   CLI-only (explicit cache lifecycle outside TUI).
3. **A — Conan auto-profile:** default-mode `deps install`/materialization initializes
   workspace-local home and runs `conan profile detect --force` once when `profile` is
   omitted, recording profile digest in local-state/provenance; explicit `profile`
   remains preferred and locked/frozen verify existing profile/digest without detect.
