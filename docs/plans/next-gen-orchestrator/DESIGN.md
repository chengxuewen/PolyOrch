# PolyOrch Next-Generation Detailed Design

| Field | Value |
|---|---|
| Status | Implementation design for the replacement line; proposal, not implemented |
| Date | 2026-12-18 (D65 revision 2026-12-21) |
| Basis | D56-D65; [ARCHITECTURE.md](./ARCHITECTURE.md), [PLAN.md](./PLAN.md), [WHITEPAPER.md](./WHITEPAPER.md) |

This document defines the concrete contracts to implement. Normative keywords (MUST,
SHOULD, MAY) describe requirements for the new implementation; nothing here is implemented
on the current branch. External claims are cited inline or in the Evidence Notes (C2)
section at the end.

## 1. Proposed Implementation Layout

The new development line is a standalone Rust workspace; the old CMake helper surface is
not carried as a compatibility layer. The proposed layout is:

```text
Cargo.toml                       # workspace; license = "MIT OR Apache-2.0"
Cargo.lock                       # committed workspace dependency lock (D65)
rust-toolchain.toml              # pinned Rust toolchain + rustfmt/clippy (D65)
bootstrap.sh                     # sole contributor bootstrap; v1 Linux x64 (D65)
CONTRIBUTING.md                  # contributor/onboarding/mirror docs (Phase 1b; D65)
LICENSE-APACHE / LICENSE-MIT
THIRD_PARTY_NOTICES              # incl. vendored QuickJS MIT copyright/license
vendor/quickjs/                  # pinned official QuickJS 2026-06-04 snapshot + patches + provenance
crates/
  polyorch-cli/                  # binary entry point, CLI/JSON/events/exit codes
  polyorch-core/                 # model, graph, planner, scheduler, operations, provenance
  polyorch-config/               # polyorch.toml parser + JSON schema export
  polyorch-lock/                 # lockfile schema, canonical digest, locked/frozen checks
  polyorch-script/               # embedded QuickJS engine, JS host API, isolated runner
  polyorch-adapters/             # built-in cargo, cmake, process adapters
  polyorch-providers/            # built-in pixi/system env provider (v1); later providers
schemas/
  polyorch.schema.json           # config (schema integer)
  polyorch-lock.schema.json      # lock (schemaVersion integer)
  query.schema.json              # query envelope + per-command data
  events.schema.json             # NDJSON events
  diagnostics.json               # immutable diagnostic registry
  diagnostics.schema.json        # diagnostic object/registry schema
  provenance.schema.json         # provenance + artifact records
tests/
  contract/                      # fake in-process and external four-face fixtures
  fixtures/                      # CMake + Cargo + Pixi + embedded JS script workspaces
  negative/                      # locked/frozen drift, invalid config, security, dirty
  golden/                        # schema/query/event snapshots
tools/                           # task glue JS/ES modules (embedded QuickJS; release wrapper)
.github/workflows/               # CI and release (Linux x64 first; vendored QuickJS C build lane)
.polyorch/                       # gitignored runtime state: runs/<run-id>/... and local-state.json
```

The core is a single Rust binary with an embedded, statically linked official Bellard QuickJS
`2026-06-04` snapshot (D64 #6). No external Python/Lua/Node runtime is bundled or required
for PolyOrch orchestration scripts; native toolchains and project dependencies come from the
selected EnvironmentProvider (Pixi in v1) or host. Building from source requires a C compiler
for vendored QuickJS; release binaries are self-contained. Host-local observations (host tool
paths/digests, verified local state) live in `.polyorch/local-state.json` and per-run
provenance, never in the committed portable lock (D64 #1).

## 2. Data Model

Core language-neutral types (JSON-serializable; field names stable once schema v1 ships):

- `Workspace`: `name`, `schema` (integer 1), `polyorch` (semver requirement), optional
  `version`; loaded from `polyorch.toml`.
- `Target`: `id`, `adapter` (primary BuildAdapter id), `manifest` path, optional typed
  adapter selectors (for example CMake `preset`/`native_target`, Cargo
  `package`/`profile`/`features` — validated native names, never raw compiler flags),
  `env`/`exec`/`deps` binding ids (single provider per binding; tasks use
  `env_binding`/`exec_binding`/`deps_binding` so the literal `env` map stays unambiguous),
  `needs` (typed refs),
  `platforms` list or `platform_set` reference, optional `requires_host`, optional typed
  non-build `description`/`labels` (no free-form `metadata` bag). No compiler flags,
  dependency versions, link options, or commands.
- `Edge`: normalized `from`, `to`, kind derived from ref form (`target` build/test/etc,
  `task`, `artifact`), optional artifact selector. Duplicate normalized edges fail.
- `Artifact`: canonical ref `artifact:<target>/<artifact-id>` (one grammar; `<artifact-id>`
  is the adapter-declared artifact key, e.g. `bin/host`, `lib/libengine.so`), `kind`
  (binary/library/wheel/dist/image/...), workspace-relative locator or coordinates, media
  type, content/tree digest (only in provenance/artifacts, never in lock), origin
  target/command, optional structured platform prerequisites (D62/S4), classification
  `core-computed|plugin-reported` for untrusted metadata.
- `Platform`: canonical `os-arch` plus optional libc/triple/ABI and structured
  prerequisites (libc family/linkage, glibc/libstdc++/kernel minimums, optional distro
  constraint, later macOS/MSVC minimums); target `requires_host` and provider capability
  records.
- `EnvironmentSnapshot`: provider identities, resolved toolchain/interpreter paths and
  versions, provider lock hashes, optional image digest, `locked`/verified status and
  `sandboxed` flag (host v1 is `sandboxed: false`; `hermetic` is reserved for sandboxed
  execution per D64 #2).
- `Task`: `id`, kind (`native`, `copy`, `link`, `exec`, `group`), typed `needs`, platform
  filter/`platform_set`, `inputs`/`outputs`, `cwd`, literal `env`, `pass_env`, `secrets`,
  optional `timeout`, `exclusive`, optional `limits` (JS script budgets), script
  `runtime = "js"` + path + literal `args` or command array; kind-specific fields
  (`language-level`: native `target`+`verb`; copy `from`/`to`/`exclude`/`replace`; link
  `mode`/`from`/`to`/`replace`; exec command XOR script; group `needs` only).
- `Operation`: one Rust implementation + schema per built-in atomic operation (`fs.copy`,
  `fs.link`), uniformly exposed as TOML task, leaf CLI command, and generated JS host
  binding; additional host fs primitives (`readFile`/`writeFile`/`mkdir`/`readDir`/`stat`/
  `remove`/`rename`) share the same fd-relative file layer/confinement rules.
- `Plugin`: `[plugins.<id>]` with `kind = adapter|environment|dependency|execution`,
  explicit `command` argument array (no shell/no implicit PATH/no download), optional
  `env`/`pass_env`/`secrets`; lock/provenance records logical identity (id, kind,
  self-reported name/version at initialize, protocol version, command digest) and local
  path/executable digest via portable-lock/local-state rules; plugin metadata is untrusted
  code-execution-boundary input (D64 #12).
- `ProvenanceRecord`: own schema/version; PolyOrch version + embedded QuickJS version
  (concrete `2026-06-04` snapshot), schema/protocol versions, source commit + dirty state,
  `dev|release|unverified` origin marker, target/task/adapter/plugin, command/cwd,
  toolchain/interpreter, artifact platform prerequisites, environment snapshot digest,
  script path/digest, canonical tree input/output digests, gate/test results, secret names
  only (never values), redaction/limits/seed metadata; fields classified core-computed vs
  adapter-reported, with core recomputing digests (D64 #10).

Language identifiers/language lists are typed non-build metadata for UI/filtering only;
behavior is driven by the primary adapter and capability flags. A target has one primary
adapter; multi-tool pipelines connect through artifacts/typed needs and explicit locator
bindings.

## 3. `polyorch.toml` Schema v1 (Draft, closed per D64 #4)

Top-level tables: `[workspace]`, `[defaults]` (optional), `[targets.<id>]`, `[env.<id>]`,
`[deps.<id>]`, `[exec.<id>]`, `[platform_sets.<id>]`, `[tasks.<id>]`, `[plugins.<id>]`.
Rejection rules: unknown keys, absolute/escaping paths, build flags/dependency versions/
commands outside task/process descriptors, multiple primary adapters, duplicate ids,
unknown refs, duplicate normalized edges, cycles, ambiguous bare ids MUST fail validation
with stable diagnostics.

### 3.1 Bindings, platforms, references, platform sets (D60/A3, D64 #3/#4/#5)

- `[env.<id>]` = EnvironmentProvider binding with **single** `provider = "..."` (v1:
  `"pixi"` or explicit `"system"`; later conda/SDK). Extra typed fields: `manifest`
  (workspace-relative, default `pixi.toml`), `lockfile` (default sibling `pixi.lock`),
  `environment` (Pixi environment name, default `default`). No provider list/fallback.
- `[deps.<id>]` = optional DependencyProvider binding, single `provider` (v2 vcpkg/Conan)
  with typed workspace-relative `manifest`/`lockfile`/`profile` and native `triplet`
  selectors (provider-specific unsupported fields fail validation; no raw flags).
- `[exec.<id>]` = ExecutionProvider binding, single `provider = "host"` or Phase 2a-2
  `docker`/`podman` with typed `image`, `digest`, `uid`, `gid`, `network`, and
  workspace-relative `mounts` fields.
- Targets/tasks MUST resolve `env` and `exec` explicitly from their own fields or
  `[defaults]`; ambiguity/missing binding is validation error. Targets use `env`/`exec`/
  optional `deps` binding ids; tasks use `env_binding`/`exec_binding`/optional
  `deps_binding` binding ids (the task `env` key remains the literal string map). Multiple
  named bindings are allowed in the workspace; each target/task selects one. `system`/`host`
  are explicit values, never silent fallback; `--locked`/`--frozen` never substitute a
  provider (D64 #2).
- `[defaults]` may declare `env`, `exec`, optional `deps`, optional `platform_set`;
  explicit fields override.
- `[platform_sets.<id>] platforms = ["linux-x64", ...]` is a named canonical-platform list.
  Targets/tasks use either inline `platforms = [...]` or `platform_set = "<id>"` (mutually
  exclusive). It is pure data only: no variable interpolation, no conditionals, no template
  evaluation, no synthetic IDs.
- `[plugins.<id>]`: see §5.5/§6.3; explicit `kind`, `command` array, env allowlists.
- Canonical platform IDs map at adapter/provider boundaries (table unchanged: `linux-x64`,
  `linux-arm64`, `macos-x64`, `macos-arm64`, `windows-x64`, `android-arm64`, `ios-arm64`).
  Only `linux-x64` required in v1; other platforms added only with CI evidence. Targets may
  declare `requires_host` (for example iOS/macOS builds need macOS host).
- Structured platform prerequisites sit beside ID: `libc: "glibc"|"musl"|"static"`,
  `glibc_min`, `libstdcxx_min` (symbol-version floor with family prefix, e.g.
  `GLIBCXX_3.4.19` or `CXXABI_1.3.13`; full schema spelling in §12.2), optional
  `linux_kernel_min`,
  `distro_constraint` default None; later macOS/MSVC. Phase 2c/3 host/ELF checks before
  execution/import; explicit declarations may raise not lower derived requirements.
- Typed `needs` grammar: `target:<id>` (default verb = build), `target:<id>#<verb>`
  where verb is one of adapter-declared `build|test|pack|clean|run`, `task:<id>`,
  `artifact:<target>/<artifact-id>`. Canonical artifact ref string is
  `artifact:<target>/<artifact-id>` everywhere (artifact records, lock plan, needs, CLI);
  `<artifact-id>` is an adapter-declared key with validated character grammar/escaping
  (fixed in schema, e.g. `[A-Za-z0-9._-]+(/[A-Za-z0-9._-]+)*`; no `:`, `#`, `..`).
  Edge kind derives from ref form; duplicate refs fail; adapters never auto-infer
  cross-target edges (D62/S6).
- Target selector fields are adapter-validated native names only (e.g. CMake `preset`,
  optional `native_target`; Cargo `package`, `profile`, `features`); raw compiler/linker
  flags/options are rejected. Native manifests remain authority.

### 3.2 Illustrative example (v1-valid subset; future-phase targets marked)

```toml
[workspace]
name = "acme"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"
platform_set = "linux"

[platform_sets.linux]
platforms = ["linux-x64"]

[targets.cpp_core]
adapter = "cmake"
manifest = "native/CMakePresets.json"
preset = "release"
# deps omitted in strict v1 fixture unless provider exists (future vcpkg example below)

[targets.host]
adapter = "cargo"
manifest = "crates/host/Cargo.toml"
package = "host"
profile = "release"
needs = ["target:cpp_core"]

[env.dev]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[exec.host]
provider = "host"

[tasks.gen_bindings]
kind = "exec"
script = "tools/gen_bindings.js"
runtime = "js"
args = ["--format", "json"]
cwd = "."
inputs = ["idl/**/*.idl"]
outputs = ["generated/"]
limits = { time = "60s", memory = "256MiB", stack = "1MiB" }
needs = ["target:cpp_core#build"]

[tasks.copy_assets]
kind = "copy"
from = ["frontend/dist/"]
to = "out/www/"
exclude = ["**/*.map"]
replace = false
needs = ["target:host#build"]

[tasks.link_lib]
kind = "link"
mode = "symlink"
from = "build/libengine.so.1"
to = "out/lib/libengine.so"
replace = true
needs = ["target:cpp_core#build"]

[tasks.release_ready]
kind = "group"
needs = ["target:host#test", "task:gen_bindings", "task:copy_assets", "task:link_lib"]

# Example only (future-phase; requires declared provider/plugin):
# [deps.cpp]
# provider = "vcpkg"
# [plugins.custom_adapter]
# kind = "adapter"
# command = ["tools/my-adapter", "--stdio"]
```

### 3.3 Task, operation, filesystem, and script rules (D60/A4, D64 #3/#4/#5/#7/#8)

- `native`: fields `target`, `verb` (adapter-declared); forwards to adapter/native verb; no
  duplicated build semantics.
- `group`: aggregation/gate task with `needs` only; no command/outputs; used for entry
  points like release checks.
- `copy`: `from` (string or list), `to` (single destination), optional `exclude` glob list,
  optional `replace` boolean. `to` IS the declared output; generic `outputs` is rejected
  for copy/link. Paths workspace-relative; fd-relative confinement at runtime (no lexical
  pre-check/open race); symlinks not followed by default; symlink entries may be preserved
  only when target resolves inside workspace (out-of-workspace links fail); non-regular/
  special files and multi-link source files rejected; executable bit preserved,
  setuid/setgid/sticky stripped; owner/xattr/ACL not copied; directory destination does
  NOT merge: existing non-empty directory fails with stable diagnostic; `replace = true`
  atomically replaces only a single file/symlink/empty directory via same-parent
  temp+rename; non-empty directory replacement explicitly fails. Glob dialect fixed:
  `/` separated, `*`, `**`, `?`, `[chars]`, case-sensitive on Linux v1; no brace/extglob;
  `exclude` separate list; deterministic sorted traversal; escaping patterns rejected.
- `link`: `mode = "symlink" | "hardlink"`, `from`, `to` (declared output), optional
  `replace`. Workspace-confined source/destination; symlink target must stay inside
  workspace and be normalized relative; hardlink only regular same-filesystem files;
  permission/cross-device failures stable and never degrade to copy; atomic replace rules
  same as copy.
- `exec`: XOR of `command` argument array (no shell/`$`/glob expansion) OR `script`
  workspace-relative path + `runtime = "js"` + optional literal `args` array. `cwd` inside
  workspace. No multi-line shell text in TOML; packaging/archives/compiler-link work are
  not built-in operations (use native tools/adapters/exec).
- `inputs`/`outputs`: declared for audit/provenance (and future caching; D64 cache-key
  descriptor fields recorded now, no cache implementation). Copy/link outputs derive from
  `to`; exec/native declare outputs explicitly. Outputs stay under declared paths.
- **Built-in operation registry + JS host API (D64 #7):** one Rust implementation/schema/
  diagnostics for `fs.copy`/`fs.link` exposed as TOML task, leaf CLI, and JS host binding;
  plus workspace-confined host fs primitives needed for layout/manifest generation:
  readFile (text/bytes), writeFile (only under declared outputs, atomic temp+rename),
  mkdir (recursive), readDir, stat, remove, rename (writes confined to declared outputs).
  All use the same fd-relative file layer and diagnostics; parity tests cover copy/link
  across TOML/leaf CLI/JS. No archive/package implementation in core.
- **Embedded JS runtime (D64 #6/#7):** official Bellard QuickJS `2026-06-04` snapshot,
  vendored/LICENSE/patches, statically linked; bytecode (`JS_ReadObject`/qjsc) and `std`/
  `os` modules disabled; ES modules `.js`/`.mjs` only; imports only relative to workspace
  files (reject bare/node_modules/absolute/`..`/escaping symlinks; dynamic import subject
  to same rules); per-task isolated runtime/module cache; runner self-spawned same-binary
  subprocess with captured logs/exit; resource limits default time 60 s (task `timeout`
  overrides), memory 256 MiB (`JS_SetMemoryLimit`), C stack 1 MiB (`JS_SetMaxStackSize`),
  interrupt-tick quota documented for pinned engine, log/event buffer 16 MiB; cancellation
  via interrupt handler + process-tree cleanup; sync host fs API; deterministic profile:
  fixed UTC timezone/locale, prelude-provided deterministic clock/seeded PRNG
  (seed/clock recorded if configurable). Runner is resource/fault containment, NOT an OS
  security sandbox (host scripts are trusted repo code); no shell/child-process/network
  host binding.
- **JS task context/logging/errors:** read-only `polyorch.task` context (id/kind/cwd/
  platform/inputs/outputs/args/authorized env+secret names/values only via allowlist);
  `polyorch.log`/console to bounded redacted task logs/events; throw/rejected top-level
  await/`polyorch.fail` maps to task failure exit 1 + stable diagnostic; no secret values
  in errors/stack; `polyorch.d.ts` generated from the same interface schema and checked.
- **Environment/security (D64 #10):** default clean provider environment + literal `env`;
  host variables only via `pass_env` (missing variable fails hard), secrets only via
  `secrets` (missing fails); precedence `task.env` > `secrets` > `pass_env` > provider env
  > platform defaults; same name conflict rejected at validation or secrets precedence
  documented in schema. Streaming redaction of known declared secret literals in textual
  logs/events/diagnostics/errors BEFORE persistence/emission with bounded overlap buffer
  (covers chunk/line splits), `<redacted:NAME>` placeholder; honest contract: transformed/
  encoded/binary output and secrets written by tasks into artifacts are NOT guaranteed
  removed (rotate on suspected leak); secret names may be recorded, values never in lock/
  config/provenance/events. No implicit global hooks. Dirty sources/dev overrides never
  release (see §4/§8).
- **Process target manifest:** `[targets.x] adapter = "process"` requires `manifest` path
  whose TOML reuses the task schema subset (per-verb tables with exec command/script,
  env/pass_env/secrets, inputs/outputs/artifacts); same validation/security, no second
  config language; or targets use `exec`/`group` tasks directly.
- **Release guard (D64 #10):** release marker requires git repo available; exact check
  `git status --porcelain=v2 -z --untracked-files=all --ignore-submodules=none` clean at
  start and after build (after-build ignores declared output paths, `.polyorch/` and
  gitignored files but verifies config/lock/scripts/tracked inputs unchanged); config,
  lock, task scripts tracked at HEAD and unchanged; no dev override (`--source`,
  `POLYORCH_DEV_SOURCE`, `.polyorch.local.toml`); lock present and matching; no git =>
  dev/unverified; release artifacts only from clean tagged commit. Local provenance is
  audit metadata, not signed/tamper-proof; Phase 2 attestations handle publisher
  authenticity.

## 4. Lockfile, Canonicalization, Locked/Frozen Modes, and Probe Purity (D64 #1/#2)

### 4.1 Lock content (portable resolution projection)

`polyorch.lock` is deterministic canonical JSON (pretty-printed; parsed identity compared
via RFC 8785 JCS over the resolution projection, so whitespace reformatting does not
fail). It records resolution/plan only and MUST NOT contain artifact content digests or
host-specific observations:

```json
{
  "schemaVersion": 1,
  "generatedBy": {"polyorch": "0.1.0", "adapters": ["cmake", "cargo", "process"]},
  "inputDigests": {"config": "sha256:...", "scripts": "sha256:...", "nativeIdentities": {"cmake": "...", "cargo": "..."}},
  "platforms": {
    "linux-x64": {
      "targetGraphDigest": "sha256:...",
      "targets": ["cpp_core", "host"],
      "adapters": [{"id": "cmake", "contract": "builtin-1"}, {"id": "cargo", "contract": "builtin-1"}],
      "providers": {
        "env": [{"id": "pixi", "version": "0.1.0", "protocol": "builtin-1", "lockPath": "pixi.lock", "lockDigest": "sha256:...", "locked": true}],
        "deps": [],
        "exec": [{"id": "host"}]
      },
      "tools": [{"name": "pixi", "version": "0.87.0", "source": "host"}],
      "environment": {"scriptEngine": {"name": "quickjs", "version": "2026-06-04", "snapshot": "sha256:..."}, "snapshotDigest": "sha256:...", "locked": true},
      "artifactPlan": [{"id": "artifact:host/bin/host", "kind": "binary", "target": "host"}]
    }
  }
}
```

- **Identity comparison:** `--locked`/`--frozen` compare the selected platform slice's
  resolution projection (input digests, target graph digest, adapters contract ids,
  providers/lock digests, environment snapshot digest, concrete script engine version/
  snapshot, tool logical identities, artifact plan) — NOT `generatedBy` informational
  versions, host paths/digests, or local state. Built-in adapter crate package versions
  are informational; only a contract/protocol version change affecting resolution is
  part of identity. QuickJS version/snapshot mismatch under locked/frozen fails. Host
  absolute paths/executable digests go to `.polyorch/local-state.json`/provenance; managed
  tool digests come from pinned catalog; host tools are verified by exact locked version
  and observed digest recorded in provenance/local state (ported lock validates on another
  host with different tool path). Default writes all resolved declared platform slices
  from day one; unsupported valid platform slice -> SKIP exit 3, never silent omission.
- **Input digests:** canonical normalized `polyorch.toml`, referenced task scripts, and
  adapter-declared build-affecting native manifests/lock identities (or explicit
  non-hermetic marker); excludes lock itself, outputs, logs, git metadata, local state.
  `nativeLocks` entries record path+digest; CMake adapter returns a normalized identity
  from presets/File API inputs; providers without native lock emit snapshot digest or mark
  non-locked/non-hermetic.
- **Provenance/artifacts** emitted by builds into private run dir; lock never stores them.

### 4.2 Modes and honest guarantee boundary (D64 #2)

Three separate tiers:

1. **Locked resolution**: portable lock matches declared inputs on selected platform.
2. **PolyOrch-managed no-network/no-install/no-lock-write**:
   - **default**: probes inputs (read-only probes; explicit configure when needed), may
     write lock atomically and materialize environments through providers.
   - **`--locked`**: asserts lock matches; MUST NOT modify lock; MAY invoke provider
     `materializeLocked` (e.g. Pixi `pixi install --locked`) to provision missing locked
     environments/download locked packages; no implicit tool-binary download; provider/
     tool selection cannot change (no silent `system` substitution; `system` allowed only
     if already selected in config/lock, recorded as `locked: false`/non-hermetic).
   - **`--frozen`**: implies locked PLUS PolyOrch performs no network calls, no downloads,
     no installation/materialization, no lock/environment/tool writes; locked tools/
     environments must already exist and verify (managed digest/verify; host version+
     local digest if present); all selected providers must have verifiable locked identity
     (`system`/non-hermetic rejected); dev overrides rejected; embedded QuickJS requires
     no interpreter download. Allowed writes: task outputs under declared paths, private
     run logs/events, provenance, local state within `.polyorch/`. No OS-level network/
     filesystem isolation claim for host execution (native tools may still access host/
     network unless project tools enforce offline; adapters pass offline flags where
     defined and preflight what they can; e.g. Cargo `--locked`/`--offline`, CMake no
     auto-fetch + `FETCHCONTENT_FULLY_DISCONNECTED` caveat, Pixi never translate
     PolyOrch `--frozen` to Pixi's weaker `--frozen`).
3. **`hermetic` / `sandboxed`**: reserved for future ExecutionProvider container/sandbox
   where network/filesystem/clock isolation is actually enforced; v1 host builds never
   claim `hermetic: true`.

Provider command mapping is contract-tested by fake providers: PolyOrch `--locked` may
call `materializeLocked` (Pixi internally `--locked`), `--frozen` only `verifyLocked`/
already-present activation (never Pixi `--frozen` as a substitute for PolyOrch freshness
checks); Cargo receives `--locked` (locked) / `--locked --offline` (frozen); CMake probe
configure only when explicit.

### 4.3 Read-only probe vs configure; resolution algorithm

- BuildAdapter/Provider capability declares `readonly_probe` and `probe_requires_configure`;
  `plan`/`--dry-run` calls only read-only probes (static manifest/preset/lock parsing,
  pre-generated File API data if present; `cargo metadata --locked --offline` under
  locked/frozen). If complete graph needs configure/execution, fail/emit stable diagnostic
  (e.g. `POLYORCH_ADAPTER_PROBE_NEEDS_CONFIGURE`, final code in registry) with explicit
  configure/probe-execution entry hint; never silently execute project code. Plain `build`
  may run explicit configure as part of its plan as disclosed.
- Resolution algorithm: parse/validate manifest strict schema -> read-only probes (or
  explicit configure) -> canonical target graph/platform expansion/input digests (JCS) ->
  collect native lock identities/provider snapshots -> default write lock atomically /
  locked compare & fail on mismatch without modifying -> locked materialize; frozen verify
  only -> build writes outputs/provenance -> release guard check. Artifact content digests
  never enter lock.

## 5. Built-in Extension Contracts (D64 #3/#5/#6/#12)

### 5.1 Common capability card and execution context

Before Phase 1 implementation, publish normative Rust trait signatures and capability
structs. Every built-in face exposes a typed capability record:

```rust
struct CapabilityCard {
    face: Face,                       // adapter | environment | dependency | execution
    verbs: Vec<Verb>,                 // adapter: build/test/pack/clean/run; others empty
    readonly_probe: bool,             // safe static/read-only probe for plan/--dry-run
    probe_requires_configure: bool,   // full graph needs explicit configure/execution
    supports_job_hint: bool,          // accepts bounded worker quota / jobserver
    supports_cancel: bool,
    supports_events: bool,            // streaming logs/diagnostics/artifacts
    contribution_kinds: Vec<ContributionKind>, // env delta, toolchain file, prefix, lock identity, container spec...
    declares_outputs: bool,           // complete output set for safe parallel eligibility
    network_required: bool,           // preflight/skip under frozen if not satisfiable
    protocol_contract: String,        // internal/external contract version
}
```

Adapters/providers receive a `RunContext`: mode (`default|locked|frozen`), selected
canonical platform, workspace root/out dirs, resolved env delta, cwd, cancellation token,
event/log sink (redaction applied), timeout/limits, task secrets only via explicit
allowlist, and resolved provider contributions/artifact locators. Errors map to stable
diagnostic objects (`code`, `severity`, `message`, `help?`, `detail?`); no ad-hoc codes;
no writes outside declared outputs/build dirs; no implicit shell/network/fallback.
Capability/behavior contract fixtures (fake in-process for Phase 1, fake external JSON-RPC
for Phase 2) exercise every field.

### 5.2 BuildAdapter

Required operations (capability-gated): `probe_readonly`, `probe_configure` (explicit,
never called by plan/dry-run/frozen unless allowed?), `graph`, `plan`, `build`, `test`,
`pack`, `clean`, `run` (if supported), `artifacts`.

- **CMake adapter:** reads `CMakePresets.json` (and optional pre-generated File API reply)
  in read-only probe; configure/File API generation only in explicit configure/run path;
  adapter owns/validates out-of-tree build root under declared workspace output/state dir
  (e.g. `.polyorch/build/<target>/<platform>/<preset>/`) and rejects a preset `binaryDir`
  resolving inside the native source directory (or outside declared output/state) with
  stable diagnostic; native target selector `preset` + optional `native_target`; build/
  test/clean through native CMake; pack = native install into declared staging; artifacts
  reported with workspace-relative locators + optional native coordinates; zero source-dir
  writes; native parallelism/jobserver preserved.
- **Cargo adapter:** reads `cargo metadata --format-version 1` with `--locked`/`--offline`
  mapping per mode; selectors `package` (optional; default follows Cargo default-members
  and is printed in plan), `profile` (native profile name), `features` (native feature
  names, optionally `all_features`/`no_default_features` booleans validated against
  metadata); no raw rustc flags; build/test/pack/clean via native cargo; always
  `--message-format=json` (stable/versioned) to map compiler diagnostics/artifacts; test
  result outcome = exit code + logs (nightly-only test JSON not relied on); artifacts from
  compiler-artifact messages; `owns_dependencies = true`.
- **Process adapter:** manifest uses the same task schema subset (per-verb tables with
  exec command/script, env/pass_env/secrets, inputs/outputs/artifacts), same validation
  and security; no second config language; no shell expansion; outputs/artifacts explicit.
- Future adapters follow same trait/capability/contribution rules; no per-language plugin
  surface.

### 5.3 Toolchain/EnvironmentProvider (v1 Pixi + explicit system)

Operations: `probe_readonly`, `resolve` (toolchains/interpreters paths/versions + explicit
env delta), `lockIdentity`, `materializeLocked` (allowed under `--locked`, never frozen),
`verifyLocked` (frozen), `metadata`.

- `[env.<id>]` typed binding: `provider = "pixi"`, optional `manifest` (workspace-relative,
  default `pixi.toml`), `lockfile` (default sibling `pixi.lock`), `environment` (Pixi
  `[environments]` name, default `default`); native pixi manifests/locks remain truth and
  are never rewritten; read-only probe reads them; mode mapping per §4.2 (locked may call
  `pixi install --locked` via materializeLocked; frozen only verifyLocked/already present,
  never `pixi --frozen` as freshness check replacement). Environment delta is explicit and
  namespaced; core injects PATH into command plans, never globally prepends.
- `provider = "system"` is explicit, `locked: false`/non-hermetic, rejected under frozen;
  no silent fallback. Host PATH tool discovery explicit/recorded path+version; host tool
  executable digest recorded in provenance/local state (portable lock rules §4.1); 0a/1a
  tests verify mode command translation with fake provider + real Pixi fixture.
- Narrow managed tool store remains Phase 2 (D62/S5): pixi/optional uv only; explicit
  `polyorch tool install <name>@<version>`, pinned catalog URL+SHA-256, atomic locked
  cache, verify/remove, frozen verify-only, no implicit downloads; plugin binaries are NOT
  in the managed store.

### 5.4 DependencyProvider / ExecutionProvider / provider contribution / artifact handoff

- DependencyProvider operations: `probe_readonly`, `resolve`/`materialize`, `lockIdentity`,
  `explain`; Phase 2 vcpkg/Conan keep native manifests/baselines/profiles/locks authoritative;
  no second package lock; independent namespaces/conflict diagnostics.
- ExecutionProvider operations: `probe`, `run`, `cancel`; host v1; Phase 2 Docker/Podman
  digest-pinned image, explicit UID/mount/network/platform, stdout/stderr isolation; image
  packaging is a separate artifact task. Container commands see workspace via mount at
  same relative paths.
- **Provider contribution protocol (D64 #3):** providers return typed namespaced
  contributions (env deltas, toolchain file paths, package search prefixes, lock snapshot
  identity, container spec) consumed by adapters' declared `contribution_kinds`. Multiple
  contributors to the same key must match or fail with stable conflict diagnostic; never
  silent overwrite. CMake toolchain/prefix can flow via standard env/preset paths
  (`CMAKE_TOOLCHAIN_FILE` env supported since CMake 3.21, `CMAKE_PREFIX_PATH`, presets);
  adapters translate contributions into native standard channels; no compiler flags/options
  transcribed into `polyorch.toml`.
- **Artifact handoff (D64 #3):** producer declares artifact records with canonical
  `artifact:<target>/<artifact-id>` and workspace-relative locator/coordinates; consumer
  explicitly declares artifact needs/bindings in config/task (`needs` plus typed locator
  binding); core passes a standard artifact manifest/locator env or explicit named binding
  to downstream; tasks/scripts access via `polyorch.task`; no implicit path guessing or
  `$VAR` interpolation in config; unknown refs/cycles fail.
- **Built-in operations under ExecutionProvider (D64 #3):** `copy`/`link`/host fs
  primitives always execute on the host workspace (staging/layout/atomic replace/
  permissions); container-executed commands see the mounted workspace; UID/owner mismatch
  yields stable diagnostic, no silent fallback.

### 5.5 Plugin trust/pinning and operation registry

- Built-in operation registry: single Rust implementation/schema/diagnostics for `fs.copy`
  and `fs.link`; exposed as TOML task, leaf CLI, and JS host (`polyorch.fs.copy`/`link`)
  with generated `.d.ts`; host fs primitives share same core file layer.
- External plugins: configured only via `[plugins.<id>]` (see §6.3/§7); explicit command
  no shell/no implicit PATH/no auto-download; clean launch env with explicit pass_env/
  secrets; trust-equivalent to project code execution, no host sandbox (network/host files
  not restricted in v1); lock/provenance logical identity + local executable digest
  verification per §4.1; plugin-reported events/artifacts/metadata untrusted, core
  validates/recomputes digests/owns authoritative events, diagnostics, final exit code;
  protocol spec §6 and four-face fixtures gate external exposure.

## 6. External Process Protocol (Phase 2 gate; D64 #12)

Phase 1 keeps internal Rust trait seam + fake in-process fixtures; external processes are
NOT exposed. Phase 2 entry gate: normative spec in this section written as versioned
schemas, four-face fake external plugins and all negative fixtures passing, plugin
config/pinning/trust implemented. `shutdown`/`exit` lifecycle and error table frozen too.

### 6.1 Transport, versions, lifecycle

- UTF-8 JSON-RPC 2.0, newline-delimited one message per line (no embedded raw newlines;
  JSON escapes newlines); stdout protocol-only (anything else is protocol violation),
  stderr logs captured by core; **batch requests rejected**; protocol v1 **forbids reverse
  requests** (plugin→core requests forbidden; respond MethodNotFound; notifications from
  plugin allowed).
- `protocolVersion` format fixed in protocol table (e.g. `"1.0"` `MAJOR.MINOR`);
  `initialize` request params `{clientInfo:{name,version}, supportedProtocolVersions:[...],
  capabilities:{...}}`; response `{protocolVersion, serverInfo:{name,version},
  capabilities:CapabilityCard}`; PolyOrch accepts a listed supported version; unknown/
  unsupported versions return fixed error listing supported versions and terminate;
  requests/notifications before initialize except exit -> fixed `NotInitialized` error
  (notifications dropped except exit); `initialized` notification after successful
  initialize; then capability-gated methods only.
- Application error code table (codes -32001..-32007 lie outside the JSON-RPC
  reserved/pre-defined range -32768..-32000, inside the implementation-defined
  server-error range -32000..-32099; JSON-RPC 2.0 spec
  https://www.jsonrpc.org/specification) fixed in
  protocol doc: `RequestCancelled`, `UnsupportedProtocolVersion`, `NotInitialized`,
  `CapabilityUnavailable`, `Timeout`, `PluginCrashed`, `ProtocolViolation`,
  `InvalidParams` (use standard -32602 when applicable), plus standard JSON-RPC codes
  (-32700/-32600/-32601/-32602/-32603); `error.data` carries
  `{diagnostic?: {code, message, help?, detail?}, pluginCode?: number|string,
  retryable?: boolean}`; PolyOrch diagnostic codes come from its registry; plugin retains
  raw code in pluginCode/detail; secrets redacted from error messages/details.
- `shutdown` request returns null; after shutdown only `exit` notification accepted;
  `exit` notification causes exit code 0 if shutdown received before else 1; EOF also
  terminates; crashes/nonzero exit/EOF fail pending requests with stable diagnostics and
  process-tree cleanup. Limits: max line/message default 16 MiB (configurable), per-request
  timeout core-configured; bounded event/log queues/backpressure; oversized/malformed
  messages stable errors.

### 6.2 Methods/notifications per face

- Common: `initialize`, `initialized`, `shutdown`, `exit`, `doctor`, `explain`
  (capability-gated), `$/cancelRequest` notification (`params {id}` exact type match).
- BuildAdapter: `adapter/probe` (readonly/configure mode), `adapter/graph`, `adapter/plan`,
  `adapter/run` (verb build/test/pack/clean/run), `adapter/artifacts` (and `adapter/clean`
  if separate; one normative table).
- EnvironmentProvider: `env/probe`, `env/resolve`, `env/lockIdentity`,
  `env/materializeLocked`, `env/verifyLocked`.
- DependencyProvider: `dep/probe`, `dep/resolve`, `dep/materialize`, `dep/lockIdentity`,
  `dep/explain`.
- ExecutionProvider: `exec/probe`, `exec/run` (command/env/cwd/mount/UID/network/platform
  params typed), `exec/cancel` if needed; cancellation also via `$/cancelRequest`.
- **Events/logs:** plugin sends plugin→core `$/event` notifications with
  `{requestId, event}` where `event.type` is the task-level subset
  (`taskStarted`/`taskLog`/`taskDiagnostic`/`taskArtifact`/`taskFinished`); core
  validates requestId correlation and per-type allowlists, redacts secrets, rejects
  `runFinished`/core lifecycle/release and `POLYORCH_*` registry codes, reverts/normalizes
  artifacts (locator-confined core digest recomputation, classification `core-computed`
  when recomputed else `plugin-reported`), and stores internal `plugin-reported` records
  `{seq, requestId, source, event}` with per-client `seq`. These are not machine NDJSON
  events; the core event sink alone owns authoritative NDJSON events with run-global
  `seq`/timestamps/task mapping when plugin task dispatch is wired in later phases. No
  events for a request after its response; events outside an active request or over the
  event-buffer limit are protocol violations; cancelled request stops emitting non-final
  messages. Plugin cannot spoof PolyOrch diagnostic codes/exit codes/artifact digests.
- **Cancellation:** `$/cancelRequest` notification; cancelled request MUST still produce
  exactly one response (RequestCancelled error or result if already completed; race
  allowed); late/unknown id ignored; server stops work and kills its child process tree;
  core timeout sends cancel then escalates KILL after grace.
- Plugin config `[plugins.<id>]` schema: `kind`, `command` array (workspace-relative or
  explicitly configured executable; no shell expansion/no implicit PATH), optional
  `env`/`pass_env`/`secrets` allowlists; lock/provenance identity/protocol/digest verification
  per §4.1/§5.5/§7; no managed-store download; release guard covers plugin executable
  tracked/clean; documentation states full trust/no host sandbox.

### 6.3 Freeze gate fixtures

Four fake external plugins (one per face) exercise initialize/capability negotiation,
read-only probe vs explicit configure, resolve/lockIdentity/materializeLocked/verifyLocked,
run with `$/event` notifications, artifact reporting, cancellation response/races,
unsupported protocol version, pre-initialize request, unknown method/capability,
batch/reverse-request rejection, malformed/invalid UTF-8/embedded-newline/oversize line,
timeout, crash/EOF, shutdown/exit order/codes, error→diagnostic mapping/pluginCode,
secret redaction, spoofed artifact digest recomputation, plugin executable digest mismatch
rejection. Protocol open item is closed by the T2A1-1 frozen fixture suite
(`tests/contract/protocol/{tables,cases}.json`, `tests/contract/plugins/`,
`scripts/ci/check-protocol-fixtures.py`) plus the Rust core/CLI contract tests in
`crates/polyorch-core/src/plugin.rs` and `crates/polyorch-cli/tests/t2a1_plugins.rs`.

## 7. CLI, JSON, Events, Diagnostics, Schemas, Exit Codes, Scheduler (D64 #9/#10/#11/#13)

### 7.1 CLI surface and selector grammar

Workspace discovery: search current dir upward for `polyorch.toml` unless `--manifest
<path>` (path to `polyorch.toml`, not target manifest) given. `--platform <canonical-id>`
single value selects slice (default host). `--locked` and `--frozen` mutually exclusive
(`--frozen` implies locked; both => usage error 2). Dev override `--source <path>` /
`POLYORCH_DEV_SOURCE` / `.polyorch.local.toml` rejected locked/frozen. Phase 2 flags
`--jobs`, `--keep-going`, `--event-schema-version` listed with phase marker; v1 usage of
`--jobs >1`/unimplemented flag rejects exit 2. `--verbose`/log level and `--no-color`
defined; logs path documented.

Selectors: `target:<id>`, `target:<id>#<verb>` (verb build/test/pack/clean/run; default
build), `task:<id>`, `artifact:<target>/<artifact-id>`. Bare `<id>` allowed only if unique
across targets/tasks; otherwise ambiguity error exit 2. Commands:

```text
Query:     graph | list | describe <selector> | plan <selector> | doctor |
           env show <target|env-id> | artifacts | explain <selector> |
           dependents <selector> | schema
Execution: build <target-selector> | test <target-selector> | pack <target-selector> |
           run <target-or-task-selector> | clean <target-selector> |
           env install [--locked|--frozen] [env-id...] | init |
           fs copy ... | fs link ...
Flags:     --json --locked --frozen --platform <id> --manifest <path> --dry-run
           --no-color --verbose --source <path> (Phase2: --jobs N --keep-going
           --event-schema-version)
```

- `build/test/pack/clean` accept target selectors only; `run` accepts target (adapter `run`
  verb) or task (execute standalone task, including group/copy/link/exec/native);
  `pack`/`run` require selector (no implicit all). `plan <selector>` accepts target/task;
  `--dry-run` is execution-command alias of plan (read-only probes only per §4.3; never
  executes). `explain` covers graph/dependencies/planning/blocking (no cache-miss; `why`
  removed/alias documented as deprecated if kept). `env install` with no env id applies to
  all referenced envs. `init` generates v1-valid template. `dependents` read-only reverse
  graph query (not affected analysis).
- Leaf fs: `polyorch fs copy --from <path>... --to <path> [--exclude <glob>...] [--replace]
  [--json]`; `polyorch fs link --mode symlink|hardlink --from <path> --to <path> [--replace]
  [--json]`; share core file layer/validation/atomic rules, acquire workspace write lock
  (mutating), no NDJSON orchestration events; `--json` emits single query-style envelope;
  validation/confinement/usage failures exit 2, runtime I/O failures exit 1.

### 7.2 Four machine contracts, schema files, forward compatibility (D64 #11)

| Contract | Version field | Schema/registry | Evolution |
|---|---|---|---|
| Config `polyorch.toml` | `schema` integer (v1=1) | `polyorch.schema.json` | exact match; strict unknown keys; additive optional fields only with new PolyOrch version + raised `polyorch` requirement (old CLI fails clearly, never silently ignores); breaking bumps schema + explicit migrate |
| Lock | `schemaVersion` integer | `polyorch-lock.schema.json` | additive fields must not change resolution semantics; readers ignore unknown optional fields; resolution/semantic change bumps version |
| Machine interface (query envelope, NDJSON events, diagnostic object) | `schemaVersion` integer | `query.schema.json`, `events.schema.json`, `diagnostics.schema.json` + `diagnostics.json` registry | readers MUST ignore unknown fields/events/enum values; additive only; breaking bump + migration/dual-emit window |
| Provenance/artifacts | `schemaVersion` integer | `provenance.schema.json` | same additive/unknown tolerance; breaking bump + migration |

`polyorch schema --json` exports all schemas + version table + registry location. Schema
golden/unknown-tolerance/config-strict tests gate Phase 0b freeze.

### 7.3 Query/event/diagnostic contracts

- **Query commands with `--json`:** stdout always one JSON document
  `{schemaVersion, command, data, diagnostics}`; failures still emit it with `data: null`
  (or schema empty value) + diagnostics + exit code; `query.schema.json` is a
  command-discriminated `oneOf` with per-command `data` shapes for all twelve commands
  (graph/list/describe/plan/doctor/env-show/artifacts/explain/dependents/schema/
  fs-copy/fs-link) plus `data: null` for failures. Human mode diagnostics to stderr.
- **Execution commands with `--json`:** stdout always NDJSON ending with `runFinished`;
  pre-run validation/config/lock failures emit no task events but still a terminal
  `runFinished` carrying status/exitCode/diagnostics. Envelope fields: `schemaVersion`,
  `seq` monotonic emission order, `type`, `taskId?`, `timestamp` (UTC; deterministic tests
  ignore time). Payloads fixed in `events.schema.json`:
  - `runStarted`: command, mode, platform, runId, planDigest.
  - `taskStarted`: taskId, kind, ref/selector, verb?.
  - `taskLog`: taskId, stream (`stdout|stderr`), text (redacted bounded chunk), optional
    `coalesced:{count,bytes}` under stdout backpressure.
  - `taskDiagnostic`: diagnostic object (taskId).
  - `taskArtifact`: taskId, artifact record (canonical id/kind/mediaType/locator/digest?/
    prerequisites?, classification).
  - `taskFinished`: taskId, status (`success|failed|skipped|cancelled|timed_out`),
    exitCode?, durationMs, logPaths?, artifactIds?.
  - `runFinished`: status (`success|success_with_skips|failed|cancelled|timed_out|
    skipped|validation_failed`), exitCode, counts, diagnostics[], runDir?,
    provenancePath?.
  - Parallel cross-task order not promised (only plan/per-task order); tests assert
    partial-order/event-set invariants; serial runs validate full order.
- **Diagnostics:** object `{code, severity: error|warning|note|help, message, help?,
  target?, task?, related?, detail?}`; registry `schemas/diagnostics.json` entries
  `{code, severity, area, summary, explanation, help?, replacement?}`; immutable ASCII
  `POLYORCH_<AREA>_<SLUG>` fixed AREA set (CONFIG, LOCK, FROZEN, TOOL, PLATFORM, ADAPTER,
  PROVIDER, TASK, PROVENANCE, RELEASE, USAGE, INTERNAL); `message`/`help` human-editable,
  `code` immutable/deprecated keeps replacement; CI gate verifies every emitted/registered
  code and test/explanation; no ad-hoc codes; secrets never emitted; query/event/human all
  reuse same object.
- **Exit/status matrix (0–3, D64 #9):**
  - `0`: success; partial explicit SKIP after at least one executed task still `0` with
    `runFinished.status = success_with_skips` and skip diagnostics.
  - `1`: build/test/task failure, timeout, user cancel (`status cancelled|timed_out`,
    diagnostic; uncatchable SIGKILL OS aside), internal panic mapped 1 with INTERNAL
    diagnostic; Phase 2 `--keep-going` any failure still 1 with failed dependents
    skipped (v1 rejects the flag exit 2).
  - `2`: usage/config/schema/lock/frozen/tool missing/platform prerequisite not satisfied
    (e.g. glibc floor unmet), invalid workspace/plugin config; validation failures.
  - `3`: only when requested work has valid canonical platform/target but current PolyOrch
    capability unsupported and NO task executed; unknown platform id/name = config error 2.
  - `runFinished.exitCode` matches process exit; failure/validation priority over skip.
- **Scheduler/lifecycle (D64 #9):** v1 deterministic topological+lexicographic order, one
  core node at a time; native parallelism preserved; task `timeout` enforced; cancellation
  TERM grace then KILL, stop dispatch, cancellation diagnostics, drain events, terminal
  `runFinished`; Linux containment per-task process group + PR_SET_CHILD_SUBREAPER +
  /proc descendant sweep, optional delegated cgroup v2 `cgroup.kill` when available; host
  containment documented best-effort, containers Phase 2 stronger. Phase 2 `--jobs N`
  default 1: persistent token pool + GNU Make FIFO jobserver server env for capable native
  tools (Ninja 1.13+ client/Make 4.4+ FIFO), scheduler reservations for adapters with
  `supports_job_hint`; adapters without bounded capability are exclusive/serialized under
  multi-node parallel unless explicit unbounded opt-in flag warns; no `floor(N/active)`
  snapshot; output/resource lock conflicts normalized incl. globs/nesting/symlink aliases/
  declared shared resource keys; undeclared/unknown outputs => exclusive; task/adapters
  `exclusive = true` supported; fail-fast cancel siblings/process trees; `--keep-going`
  independent continue/skip dependents; per-task logs; full NDJSON event history written to
  run dir file, stdout bounded forwarder coalesces only `taskLog` under backpressure while
  lifecycle/diagnostic events are never dropped and memory stays bounded.
- **Workspace concurrency/state:** mutating commands (execution/env install/leaf fs) take
  workspace write lock; concurrent invocation fails fast exit 2 with holder diagnostic;
  read-only queries lock-free; lock released on process exit. Per-run state dir
  `.polyorch/runs/<run-id>/` (0700; log files 0600) holds events/logs/provenance/artifacts;
  retention documented (e.g. keep last N runs) and future clean command; leaf fs shares
  lock; failures leave no half-visible outputs (atomic writes).

## 8. Release, Wrapper, Versioning, QuickJS Maintenance, Contributor Bootstrap (D64 #2/#6/#8/#10/#13; D65)

- v1 release: GitHub Releases Linux x64 archive
  `polyorch-v0.1.0-x86_64-unknown-linux-gnu.tar.gz` + `.sha256` (integrity only, not
  publisher authentication); `LICENSE-APACHE`/`LICENSE-MIT`; `THIRD_PARTY_NOTICES` with
  vendored QuickJS MIT copyright/license and dependency license manifest; release only
  from clean tagged commit. Release binary statically links official QuickJS `2026-06-04`
  snapshot (pin digest/patches in `vendor/quickjs/`); end users need no Python/Node/Lua
  runtime or C compiler for orchestration scripts. Release metadata records CI-measured
  Linux compatibility baseline (glibc/libstdc++ minimums) and runs an UNCONDITIONAL
  old-glibc smoke test against a pinned container image digest/toolchain; no glibc
  bundling.
- **QuickJS maintenance (D64 #6):** update/CVE watch includes upstream changelog/CVE and
  cross-check quickjs-ng advisories; upgrades re-vendor exact snapshot, run regression +
  fuzz (parser/module/host bridge) + ASan/UBSan CI, update lock/provenance version; never
  load bytecode or expose std/os; security fixes get release note/changelog and emergency
  patch path; runner isolation is resource/fault containment, not hostile-code sandbox;
  third-party notices present in source and release archives checked by CI.
  Concrete policy (T0A-4/LR9, verified 2026-12-21; see `vendor/quickjs/PROVENANCE.md`):
  named owner PolyOrch maintainer; nightly security lane runs the sanitizer/fuzz target
  for `POLYORCH_FUZZ_SECONDS=300` (bounded PR default 2 s) against named targets
  `parser`/`module_loader`/`host_bridge` with corpus `tests/fixtures/quickjs-corpus/`;
  crash triage path `tests/negative/quickjs-regressions/`; artifacts under
  `target/quickjs-security/` retained 90 days; failure writes an escalation record and
  blocks the gate absent an explicit user ruling; ASan/UBSan flags are fixed in
  `scripts/ci/pins.json` with the compiler version recorded per run; updates re-vendor
  the exact snapshot/digest and update lock/provenance/notices/release note, never
  auto-following upstream.
- **Wrapper (`tools/polyorch`):** parses `--locked`/`--frozen`, `--source`/dev override,
  `--manifest`/workspace root BEFORE any download; `.polyorch-version` exact `X.Y.Z`
  (optional file policy documented; if present checked against workspace semver
  requirement); downloads exact platform archive from GitHub Releases, verifies SHA-256,
  rejects absolute/`..`/symlink/hardlink/device archive entries, extracts into fresh
  private (0700) temp dir, sanitizes permissions, atomically renames into private cache
  path; cached installs work offline; checksum/network failure actionable diagnostic and
  never executes unverified bytes; re-verifies cached executable digest before execution;
  never downloads/installs under `--frozen`; concurrently locked; never world-writable.
  Dev override precedence CLI `--source` > `POLYORCH_DEV_SOURCE` > `.polyorch.local.toml`
  > `.polyorch-version` locked release; rejected under locked/frozen; dev provenance
  marked dev commit/dirty; local override never modifies manifest/lock.
- **Version compatibility:** `polyorch` semver requirement (e.g. `>=0.1,<0.2`; shorthand
  `0.1` => `>=0.1.0,<0.2.0`); CLI checks before running exit 2 if unsatisfied; `schema`
  integer exact; no auto-migration in v1; future explicit `polyorch migrate`; lock records
  actual CLI/schema/QuickJS contract versions.
- **Release trust Phase 2 (D61/R3):** GitHub Immutable Releases + Artifact Attestations
  (OIDC/Sigstore, SLSA Build L2, offline bundle/trusted root) for archives/checksum/metadata;
  wrapper optional verify/print command without hard-blocking lacking `gh`; Docker buildx
  provenance/attestations + digest; cosign/minisign only non-GitHub/offline need; channels
  v1 Releases -> 2a-2 attestations + optional Docker digest image -> 2b demand-backed
  release channels one at a time on demand (Homebrew own tap, Scoop/winget,
  Pixi/conda-forge, apt/deb, cargo/npm/PyPI wrappers with documented
  owner/credentials/rollback); single
  maintainer no broad simultaneous launch; SBOM trigger-based later.
- **Repository bootstrap and contributor onboarding (D65):** released-binary users need
  no Rust, C compiler, Python/Node/Lua, or repository bootstrap; `polyorch init` generates
  a project template and `polyorch doctor` checks project prerequisites, never repository
  setup. On the new line the repository root `bootstrap.sh` is the sole contributor entry
  for v1 Linux x64 (no `.bat`/`.ps1` until Windows CI in Phase 2c); the old-line
  governance `bootstrap.sh` is not carried as product bootstrap. It checks Linux x64,
  probes/install the C compiler, sets up rustup/toolchain, runs `cargo build --locked`,
  and prints the binary path/next steps; reruns are idempotent. `-h`/`--help` prints
  English usage without network/tool checks and exits 0; unknown arguments exit 2;
  prerequisite/build failure exits 1. Flags: `--mirror cn`, `--release`,
  `--install-compiler`, `--no-install-compiler`, `-h`/`--help`; help documents side
  effects, env vars, and exit codes.
- **Bootstrap compiler policy (A+, D65):** honor explicit `CC`, then `cc`/`gcc`/`clang`,
  and verify a trivial compile+link probe (not just executable presence). Existing
  virtual environments (Dev Container/Nix/Pixi/...) are detected through `CC`/PATH and
  never trigger installation. Missing compiler: show exact OS package-manager command
  (Debian/Ubuntu `build-essential`, Fedora/RHEL `gcc`, Arch `gcc`, Alpine `build-base`,
  SUSE `gcc`), prompt `[Y/n]` default yes interactively, run via root/sudo, re-probe;
  non-interactive defaults to no system mutation + hint + exit 1; explicit
  `--install-compiler` allows unattended install; `--no-install-compiler` forbids all
  system package writes. Only install the missing compiler package (no system upgrade,
  no shell rc/PATH/Cargo-config writes, no overwrite existing compiler, no `curl|sh`
  compiler download). Optional Dev Container docs are the zero-host-change route;
  built-in Zig/Pixi/Nix/default compiler downloaders are rejected (Zig private compiler
  only as a future explicit option + new ruling).
- **Bootstrap Rust, lockfile, mirrors (D65):** commit `rust-toolchain.toml` (exact stable
  pin + `rustfmt`/`clippy` + `minimal` profile; concrete version fixed in Phase 0a),
  `Cargo.lock`, and workspace `rust-version` MSRV with CI MSRV job. `bootstrap.sh`
  downloads a pinned `rustup-init` version + SHA-256 from `RUSTUP_UPDATE_ROOT` (official
  or mirror), verifies before execution, runs `rustup-init -y --no-modify-path --profile
  minimal --default-toolchain none`, then installs the `rust-toolchain.toml` toolchain;
  no shell rc edits; helper env printed for later `cargo` use. `--mirror cn` is opt-in
  and invocation-scoped (TUNA rustup + RsProxy sparse crates via temporary Cargo config),
  never writes `~/.cargo/config.toml`/shell config; OS package mirrors remain system-owned;
  no auto geo-detection/default mirror; default build debug (`--release` optional).
  Bootstrap is repository dev tooling only: no change to `polyorch` runtime `--frozen`
  or D62/S5 no-implicit-download/provider rules.
- **Pinned bootstrap values and update procedure (T0A-3, LR8; verified 2026-12-21):**
  concrete `rust-toolchain.toml` channel is `1.100.1` (profile `minimal`, components
  `rustfmt`, `clippy`; source: `https://static.rust-lang.org/dist/channel-rust-stable.toml`,
  checked 2026-12-21); workspace `rust-version` MSRV is `1.85`; pinned `rustup-init` is
  version `1.29.4` with SHA-256
  `dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13` (source:
  official versioned archive
  `https://static.rust-lang.org/rustup/archive/1.29.4/x86_64-unknown-linux-gnu/rustup-init`
  and TUNA mirror counterpart, both checked live 2026-12-21; pins live in
  `scripts/ci/pins.json` and `bootstrap.sh`). `--mirror cn` endpoint record: TUNA rustup
  `https://mirrors.tuna.tsinghua.edu.cn/rustup` (+ `/rustup`) and RsProxy sparse
  `sparse+https://rsproxy.cn/index/` (checked 2026-12-21 from D65 evidence; endpoint
  revalidation is required on any pin or mirror update). Update owner/procedure
  (maintainer): change `rustup-init` version/SHA-256 together in `bootstrap.sh` and
  `scripts/ci/pins.json`, refresh this record's date/source and mirror endpoint
  revalidation, then run `bash scripts/ci/test-bootstrap.sh` and the `system` lane;
  records are checked by the pins-consistency assertion in `test-bootstrap.sh`.
- **Benchmark protocol (D64 #13):** harness skeleton Phase 0; baseline Phase 1b for
  100/1,000/10,000 synthetic targets measuring graph/plan time+memory; record hardware/
  OS/CI runner, cold/warm distinction, >=5 repeats, median/min/max/memory peak, checked-in
  baseline artifact; numeric SLO/regression threshold only after baseline via ruling; no
  daemon/cache/remote before measured triggers.

## 9. Verification and Test Design (D64 #1-#13; D65)

- **Phase 0b freeze gate:** schema lint/golden tests for all schema files; config unknown-key
  strict tests; unknown-field/event/enum tolerance tests; example workspace validates;
  diagnostic registry coverage/forbidden ad-hoc codes; four-face fake fixture skeletons;
  benchmark protocol skeleton; no placeholder field names.
- **Lock/probe/frozen tests:** JCS canonical digest/reformat-invariant; host A lock validates
  on host B different path; PolyOrch/adapter patch version no churn; resolution-affecting
  change fails; QuickJS version/snapshot mismatch fails; per-platform slice selection/
  unsupported SKIP; system substitution rejected locked/frozen; fake provider command
  traces assert `--frozen` never materializes/installs/network, `--locked` calls
  materializeLocked, Pixi `--frozen` not used as freshness check; Cargo flags `--locked`
  /`--locked --offline`; plan/dry-run only read-only probes (CMake configure side-effect
  fixture asserts no writes/execution; `cargo metadata` under locked/frozen flags); logs/
  provenance/output writes allowed under `--frozen`.
- **Schema/config/task/artifact tests:** target/task/binding/platform_set/plugin schemas;
  single provider/no fallback; typed selectors validated native names/reject raw flags;
  canonical artifact ref grammar/needs verbs/default build/cycles/duplicates/ambiguous bare
  ids; copy/link fields + `to` output rule; group/native/process manifests; unexpected
  unknown keys/absolute paths/commands outside allowed tables; example snippets golden
  valid; task timeout/exclusive/limits validation.
- **Adapter/provider contracts tests:** CMake out-of-tree enforcement/source-tree
  binaryDir rejection/File API lifecycle/native selector/artifact locators/pack install;
  Cargo workspace package selection/default-members printed/profile/features validation/
  JSON message mapping/test outcome; process task-schema manifest; Pixi typed binding
  fields/manifest lock environment selection/read-only probe/no rewrite; provider
  contribution protocol/conflict diagnostics/artifact locator handoff/fake contribution
  composition; container fake ExecutionProvider copy/link host-side/mount path/UID
  mismatch.
- **Filesystem/script/operation tests:** copy/link fd-relative escape/TOCTOU symlink-swap
  race/concurrent parent swap/special files/multi-link source rejection/symlink inside vs
  outside/hardlink same-device/cross-device/permission diagnostics/atomic replace
  file+empty-dir success/non-empty dir failure/no merge/exec bits/setuid strip/no
  owner-xattr ACL/glob dialect deterministic/exclude; archive adversarial extraction
  (absolute/`..`/drive/symlink/hardlink/device/FIFO/setuid/zip bomb/oversize/permission
  sanitize) for tool store/wrapper + cache permissions/concurrent lock/reverify/cleanup;
  operation registry parity TOML/leaf CLI/JS host; Linux test for fd-relative layer and
  fallback behavior; JS host API surface/read workspace/write only declared outputs/
  module relative import success vs bare/absolute/`..`/escaping symlink/dynamic import
  rejection; `std`/`os`/bytecode disabled; determinism fixed TZ/clock/PRNG; default limits
  time/memory/stack/ticks/log buffer overridable; cancellation/process-tree cleanup; log redaction.
- **QuickJS security/quality:** pinned snapshot digest/license/patches verified; fuzz
  targets for parser/module loader/host bridge; ASan/UBSan CI lane; historical CVE floor
  regression; third-party notices presence CI; no bytecode APIs used; secret redaction
  tests across chunks/lines/multiple secrets/errors; documented non-guarantees
  (encoded/binary/artifacts) verified not claimed.
- **CLI/machine/diagnostics tests:** unified selector grammar/bare-id ambiguity/operand
  requirements; `--locked`+`--frozen` conflict; `--manifest`/`--platform`; init template
  validates; doctor checks/fix hints; dependents query; verbose/log paths; leaf fs args/
  JSON/exit; query JSON golden incl failure `data:null`+diagnostics; execution NDJSON
  golden for success/failure/pre-run validation failure/cancel/timeout/partial skip/
  keep-going including terminal `runFinished` status/exitCode; event payload field/status
  enums/golden; unknown field/event/enum tolerance; exit matrix precedence/platform
  unknown vs unsupported vs prerequisite failure; schema export completeness/version
  table; diagnostic object/registry/help/CI registry gate; secret-free JSON.
- **Provenance/artifacts/secrets/release guard tests:** canonical tree SHA-256 golden
  (sorting/exec/symlink/ignore timestamps-owner-order/hardlink-special reject); input
  glob expansion; core recomputes adapter/plugin-report digest (fake spoof ignored);
  provenance/artifact schema golden/version tolerance; `.polyorch/runs/<run-id>/` 0700/
  file 0600/atomic writes; secrets precedence/secrets>pass_env/missing pass_env fails/
  missing secret fails; streaming redaction chunk boundaries; release guard matrix (staged/
  unstaged/untracked non-ignored/ignored/submodule modified-untracked-HEAD mismatch/dev
  override/no git/declared output exclusion/start vs end change) and release marker
  dev/release/unverified.
- **Scheduler/lifecycle/workspace tests:** v1 sequential ordering; task timeout enforce;
  cancel TERM grace→KILL/process group+subreaper orphan/double-fork sweep/optional cgroup
  fake; workspace single-writer lock concurrent mutating invocation fail exit 2/leaf fs
  lock/read-only queries concurrent; run dirs/log permissions/retention; stdout stalled
  consumer backpressure: only taskLog coalesced, lifecycle/diagnostic never dropped/
  bounded memory/no task deadlock; Phase 2 fake tests: persistent token pool/jobserver
  token acquire-return/fake jobserver client/bounded adapter reservation/exclusive unknown
  outputs/glob overlap/nesting/resource key serialization/fail-fast/keep-going/deterministic
  per-task/partial-order events/no global deterministic promise.
- **Plugins/external protocol tests:** `[plugins]` config validation/clean env/secret
  allowlist/no implicit PATH/no download/lock+local digest mismatch locked/frozen/release
  guard tracking; four-face fake external plugins positive/negative fixture table from §6.3
  (batch/reverse/pre-init/version mismatch/malformed/utf8/newline/oversize/timeout/crash/
  EOF/cancel race+late+cancel-then-message/shutdown exit codes/error mapping/pluginCode/
  event correlation+redaction/artifact spoof recompute/diagnostic code ownership).
- **Release/wrapper tests:** wrapper pre-download parsing locked/frozen/source/manifest;
  `.polyorch-version` exact/optional policy; archive extraction rejection cases;
  cache private permissions/concurrent lock/offline/reverify; checksum mismatch;
  old-glibc pinned-image smoke unconditional; release metadata baseline recorded; notices
  present; checksum integrity-only wording; benchmark harness protocol/repeatable baseline
  run for 100/1k/10k (hardware/cold-warm/repeats/stats/baseline artifact).
- **Bootstrap/onboarding tests (D65):** `-h`/`--help` exits 0 without network/tool
  checks/writes; unknown argument exits 2; compile+link probe rejects missing/broken
  compiler and header/linker failures; existing `CC` and virtual-env compiler skip
  package install; interactive missing-compiler prompt default Y runs exact package
  command and re-probes; non-interactive default does not mutate system and exits 1;
  `--install-compiler` allows unattended run; `--no-install-compiler` forbids writes;
  no system upgrade/shell rc/Cargo config mutation/compiler overwrite; pinned rustup-init
  download verifies SHA-256 and rejects mismatch; toolchain from `rust-toolchain.toml`
  installed, `cargo build --locked` succeeds, binary path printed, rerun idempotent;
  `--mirror cn` affects only invocation and leaves user/repo Cargo config untouched;
  clean-container package-manager matrix and no-compiler failure path; old-line
  governance bootstrap not present on new branch.
- **Benchmark/measurement:** benchmark harness graph/plan time/memory synthetic 100/1k/10k;
  export/metric formulas documented/validated from events+provenance (no silent
  telemetry).
- **Negative-proof discipline:** each gate/test observed failing on planted violation
  before trusted (C0/C2).

## 10. Phase Mapping and Deferred Items (D64 #13; D65)

- **Phase 0a:** branch topology/dual license/workspace skeleton + vendored QuickJS
  2026-06-04 build lane; add `bootstrap.sh`, `rust-toolchain.toml`, committed `Cargo.lock`
  and bootstrap contract/clean-container smoke per D65; resolve all D64 field/spelling/
  default/registry/protocol table decisions; v1-valid fixture/examples/schema drafts;
  docs contradiction cleanup; benchmark protocol skeleton; CI skeleton.
- **Phase 0b:** freeze schemas/registry/CLI/event/query/provenance/protocol skeleton after
  lint/golden/example validation/four-face fake fixture skeletons pass; afterwards additive/
  version rules only.
- **Phase 1a:** core config/graph/typed needs/artifact handoff/platform sets; CMake/Cargo/
  process adapters + capability cards; Pixi/system provider; portable lock/locked/frozen/
  probe purity; copy/link + single registry + JS host API/QuickJS runner/limits/
  determinism/.d.ts; CLI/query/events/diagnostics/exit matrix incl init/doctor/verbose/
  dependents/leaf fs; provenance/artifact digest/secrets/release guard; scheduler timeout/
  cancel/workspace lock/run dirs/log backpressure; cache-key descriptor; tests/fixture.
- **Phase 1b:** release pipeline/wrapper/checksums/notices; unconditional old-glibc pinned
  image smoke; benchmark baseline; tutorials/examples v1-valid; fresh-CI setup-pixi docs;
  contributor onboarding docs (bootstrap flags, mirror persistence, optional Dev Container)
  and full clean-container compiler package matrix; migration guide/old-line cutover
  policy; governance/docs cleanup; v0.1.0.
- **Phase 2a-1:** external protocol normative spec/freeze + four-face fake external
  fixtures + negative tests; plugin config/pinning/trust; close protocol open item.
- **Phase 2a-2:** vcpkg/Conan; Docker/Podman; narrow managed store pixi/optional uv;
  parallel `--jobs` jobserver/bounded adapter/exclusive/resource locks; Immutable Releases
  + Artifact Attestations (no channels yet; channels are Phase 2b); conda provider;
  additive SARIF/JUnit exporters; MCP server adapter after contract stability.
- **Phase 2b:** adapters by real fixture order Python(PEP 517/uv) -> Node/pnpm -> dotnet/
  NuGet -> Gradle/Android -> Flutter/Dart -> SwiftPM/xcodebuild -> Colcon/ROS 2; LuaRocks
  real rockspec; Xrepo only on recorded real demand (single ownership in 2b); TUI thin
  frontend after MCP/contract stability (D78 line/streaming; D80 full-screen UI; D81
  Workspace Outline/mouse/Action Palette with `--plain` fallback); demand-backed release
  channels one at a time with
  recorded demand/owner/credentials/rollback (LR7).
- **Phase 2c:** platforms Linux arm64 -> macOS -> Windows (CI runner ownership/cost) +
  structured prerequisite probe/ELF validation; IDE thin CLI/JSON adapter after MCP/TUI;
  Web deferred.
- **Phase 3 (measured triggers + ruling):** task cache, affected analysis, remote
  execution/cache, WASM plugins, offline mirrors/SBOM/provenance expansion, Bundle/CAS +
  future CacheBackend/BundleStore, Starlark/Pkl/CUE evaluation, selective Bazel/Buck2
  evaluation; measurement formulas/export protocol and benchmark baseline from Phase 1;
  thresholds/implementation need new rulings. Deferred: final branch name, exact numeric
  protocol error codes/field grammar in 0a, catalog entries, release credentials,
  cross-platform runner budget, historical old-line items.

## 11. Evidence Notes (C2)

External claims used in this design, checked 2026-12-18 via live web research
(search-returned page bodies unless noted); re-verify before implementation:

- JSON-RPC 2.0 specification — https://www.jsonrpc.org/specification (error codes,
  request/response/notification rules; batch allowed by spec, restricted here).
- LSP 3.18 specification — https://microsoft.github.io/language-server-protocol/specifications/specification-current (`$/cancelRequest`, cancelled requests still respond, `$/` semantics, progress).
- RFC 8785 JSON Canonicalization Scheme — https://www.rfc-editor.org/rfc/rfc8785.html.
- Cargo Book `cargo-build`/config — https://doc.rust-lang.org/cargo/commands/cargo-build.html,
  https://doc.rust-lang.org/cargo/reference/config.html (`--jobs` default logical CPUs,
  `--keep-going`, `--locked`/`--frozen` semantics).
- Pixi lockfile/tasks/installation — https://pixi.sh/latest/workspace/lockfile,
  https://pixi.prefix.dev/latest/workspace/advanced_tasks,
  https://pixi.sh/latest/installation (`--frozen`/`--locked` semantics, tasks/env, install
  channels).
- CMake `cmake(1)` — https://cmake.org/cmake/help/latest/manual/cmake.1.html (`--parallel`).
- PEP 723 inline script metadata and uv scripts — https://peps.python.org/pep-0723/,
  https://packaging.python.org/en/latest/specifications/inline-script-metadata/,
  https://docs.astral.sh/uv/guides/scripts (inline deps, `uv run`, `uv lock --script`).
- GitHub Artifact Attestations / Immutable releases — https://docs.github.com/en/actions/concepts/security/artifact-attestations,
  https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases.
- cargo-dist checksums — https://axodotdev.github.io/cargo-dist/book/artifacts/checksums.html
  (unsigned checksums catch corruption, minimal security benefit).
- Headlamp verify releases — https://headlamp.dev/docs/latest/installation/verify-releases
  (unsigned checksums do not authenticate; signed manifest pattern).
- Bazel toolchains/platforms/sandboxing — https://bazel.build/docs/toolchains,
  https://bazel.build/docs/platforms, https://bazel.build/docs/sandboxing.
- Nx config/tasks/parallelism — https://nx.dev/docs/concepts/types-of-configuration,
  https://nx.dev/docs/features/run-tasks, https://nx.dev/docs/kb/run-tasks-in-parallel.
- vcpkg manifest/versioning — https://vcpkg.io/en/docs/concepts/manifest-mode,
  https://vcpkg.io/en/docs/users/versioning; Conan lockfiles/profiles —
  https://docs.conan.io/2/tutorial/versioning/lockfiles.html,
  https://docs.conan.io/2/reference/config_files/profiles.html.
- Xmake/Xrepo boundary: repository history `docs/architecture.md:1-10` (D16) plus whitepaper.
- Ecosystem behavior claims (Flutter, Android/iOS/Xcode, Colcon, LuaRocks, Docker/Podman)
  are design assumptions to verify in their adapter/provider implementation phases;
  treat as TBD until primary-source checks are recorded there.
- Managed tool patterns: mise.lock/`mise install --locked` and checksum/provenance
  handling (https://mise.jdx.dev/dev-tools/mise-lock.html), aqua checksum verification
  and `aqua-checksums.json` (https://aquaproj.github.io/docs/reference/config/checksum,
  https://aquaproj.github.io/docs/reference/security/checksum), Bazelisk/Pixi/uv docs
  from earlier checks (2026-12-18).
- Release/channel practices: GitHub Artifact Attestations and immutable releases
  (https://docs.github.com/en/actions/concepts/security/artifact-attestations,
  https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases,
  offline verification guide), cargo-dist GitHub Attestations/Homebrew/Checksums docs
  (https://axodotdev.github.io/cargo-dist/book/supplychain-security/attestations/github.html,
  https://axodotdev.github.io/cargo-dist/book/installers/homebrew.html,
  https://axodotdev.github.io/cargo-dist/book/artifacts/checksums.html), Homebrew
  Taps/Bottles docs (https://docs.brew.sh/Taps, https://docs.brew.sh/Bottles.html).
- Diagnostics/schema evolution: Rust diagnostics/error codes/JSON output
  (rustc-dev-guide diagnostics/error-codes, rustc JSON docs), JSON-RPC/LSP specs,
  SemVer 2.0.0 (https://semver.org/spec/v2.0.0), OpenTelemetry versioning and stability
  (https://opentelemetry.io/docs/specs/otel/versioning-and-stability,
  https://opentelemetry.io/docs/specs/semconv/configuration/version-selection).
- Parallelism/output: GNU Make Parallel Output and `--output-sync` (https://www.gnu.org/software/make/manual/html_node/Parallel-Output.html),
  Nx parallel/affected/caching/remote-cache docs, Bazel Remote Execution/Caching docs
  (https://bazel.build/remote, https://bazel.build/remote/caching), moonrepo language
  tiers, colcon design/extension points (earlier checks, 2026-12-18).
- Branch/rewrite topology: Git glossary/git-checkout official docs
  (https://git-scm.com/docs/gitglossary, https://git-scm.com/docs/git-checkout) plus
  community Q&A (StackExchange/StackOverflow) treated as weaker community opinion only.
- D62 script/embedding evidence (checked 2026-12-21): QuickJS official site
  https://bellard.org/quickjs/ (small embeddable C engine, ES2025 near-complete,
  Test262 near-full); Boa repository README https://github.com/boa-dev/boa
  (self-described experimental, >90% ES coverage, no Node APIs); embedding-practice
  sources: Starlark language https://github.com/bazelbuild/starlark,
  Bazel BUILD files https://bazel.build/concepts/build-files, Buck2 docs
  https://buck2.build/docs and https://buck2.build/docs/concepts/architecture, Meson
  https://mesonbuild.com/Use-of-Python.html / FAQ / External-commands, Cargo build scripts
  https://doc.rust-lang.org/cargo/reference/build-scripts.html, Nx configuration
  https://nx.dev/docs/concepts/types-of-configuration, Turborepo configuration
  https://turborepo.dev/docs/reference/configuration, PEP 723
  https://peps.python.org/pep-0723/ and uv scripts https://docs.astral.sh/uv/guides/scripts
  (project-native Python still exists; PolyOrch orchestration scripts use embedded JS).
- D62 cache/Bundle/client evidence (checked 2026-12-21): Nx caching/remote-cache docs
  https://nx.dev/docs/getting-started/tutorials/caching and
  https://nx.dev/docs/features/ci-features/remote-cache; Turborepo caching/remote-caching
  https://turborepo.dev/docs/crafting-your-repository/caching and
  https://turborepo.dev/docs/core-concepts/remote-caching; Bazel remote-apis
  https://github.com/bazelbuild/remote-apis and https://bazel.build/remote/caching;
  Nix content-addressed paths https://github.com/NixOS/nix/blob/master/src/nix/make-content-addressed.md
  and binary cache https://nix.dev/tutorials/nixos/binary-cache-setup; ORAS
  https://oras.land/docs and https://oras.land/docs/concepts/artifact; client surfaces:
  Turborepo `--ui` https://turborepo.dev/docs/reference/configuration and
  https://turborepo.dev/docs/reference/run, Nx terminal UI
  https://nx.dev/docs/kb/terminal-ui, Nx MCP https://nx.dev/docs/reference/nx-mcp, Bazel
  BEP https://bazel.build/remote/bep, Buck2 consoles
  https://buck2.build/docs/users/build_observability/interactive_console.
- D62 platform/toolchain/dependency evidence (checked 2026-12-21): Rust platform support
  https://doc.rust-lang.org/stable/rustc/platform-support.html and rustup cross-compilation
  https://rust-lang.github.io/rustup/devel/cross-compilation.html; Nix system type
  https://nix.dev/manual/nix/development/development/building; Pixi multi-platform
  https://pixi.prefix.dev/latest/workspace/multi_platform_configuration, conda ecosystem
  https://pixi.prefix.dev/latest/conda_ecosystem, system requirements
  https://pixi.prefix.dev/latest/workspace/system_requirements; PEP 600
  https://peps.python.org/pep-0600/ and auditwheel https://github.com/pypa/auditwheel;
  uv Python install/versions/settings https://docs.astral.sh/uv/guides/install-python,
  https://docs.astral.sh/uv/concepts/python-versions, https://docs.astral.sh/uv/reference/settings;
  mise lock https://mise.jdx.dev/dev-tools/mise-lock.html and settings
  https://mise.jdx.dev/configuration/settings.html; rustup overrides
  https://github.com/rust-lang/rustup/blob/main/doc/user-guide/src/overrides.md and
  https://github.com/rust-lang/rustup/issues/4264; Bazel toolchains
  https://bazel.build/extending/toolchains and platforms https://bazel.build/concepts/platforms;
  dependency authority: Bazel https://bazel.build/concepts/dependencies, Nx inferred tasks
  https://nx.dev/docs/concepts/inferred-tasks and multi-language
  https://nx.dev/docs/features/multi-language-support, Cargo workspaces
  https://doc.rust-lang.org/cargo/reference/workspaces.html, CMake buildsystem
  https://cmake.org/cmake/help/latest/manual/cmake-buildsystem.7.html and
  target_link_libraries https://cmake.org/cmake/help/latest/command/target_link_libraries.html.

- D65 contributor bootstrap/onboarding evidence (checked 2026-12-21; vcpkg/uv/cc-rs/rust
  docs read as full-page text or raw file; mirror and devcontainer pages full-page text;
  Pixi issue row was search-snippet-only):
  - vcpkg bootstrap and docs: https://raw.githubusercontent.com/microsoft/vcpkg/master/scripts/bootstrap.sh,
    https://learn.microsoft.com/en-us/vcpkg/get_started/get-started-packaging,
    https://learn.microsoft.com/en-us/vcpkg/concepts/supported-hosts (prerequisite hints,
    pinned tool checksum, no compiler install).
  - Rust toolchain/compiler docs: https://doc.rust-lang.org/book/ch01-01-installation.html,
    https://rust-lang.github.io/rustup/overrides.html,
    https://rust-lang.github.io/rustup/environment-variables.html,
    https://docs.rs/cc/latest/cc/ (C compiler requirement; `CC`/`AR`; no bundled compiler),
    https://raw.githubusercontent.com/astral-sh/uv/main/CONTRIBUTING.md.
  - mirrors: https://mirrors.tuna.tsinghua.edu.cn/help/rustup/, https://rsproxy.cn/,
    versioned rustup-init archive URL checked on static.rust-lang.org and TUNA.
  - isolation options: https://code.visualstudio.com/docs/devcontainers/containers,
    https://nixos.org/manual/nix/stable/command-ref/new-cli/nix3-develop.html,
    https://wiki.nixos.org/wiki/Rust, https://pixi.sh/latest/tutorials/rust,
    https://pixi.prefix.dev/dev/build/key_concepts/compilers/,
    https://prefix.dev/channels/conda-forge/packages/gcc,
    https://github.com/prefix-dev/pixi/issues/5586 (snippet only; glibc/sysroot caveat),
    https://ziglang.org/learn/overview/, https://ziglang.org/download/.
  - in-repo: `DESIGN.md:53` (source build needs C compiler), `PLAN.md:169` (old-glibc
    pinned-image release baseline), old `bootstrap.sh:2-9` (governance/pixi only).
- Phase 2 release attestation sources (T0A-5, checked live 2026-12-21):
  - GitHub Artifact Attestations — https://docs.github.com/en/actions/concepts/security/artifact-attestations
    (GitHub generates attestations with Sigstore; public repositories use the Sigstore Public
    Good Instance; `gh attestation verify` is documented; offline verification guide
    https://docs.github.com/en/actions/how-tos/secure-your-work/use-artifact-attestations/verify-attestations-offline).
  - GitHub Immutable releases — https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases
    (creating an immutable release automatically generates a release attestation recording
    the release tag, commit SHA, and release assets).
  - Docker Build attestations — https://docs.docker.com/build/attestations/ (attestation
    records are wrapped in in-toto JSON and attached to the image index in a manifest for
    the final image; `--provenance` and `--sbom` flags customize them).
  These confirm the Phase 2a-2 direction only; no attestation implementation may rely on
  unchecked details and the T2A2-5 task must re-verify the concrete action/workflow UX.
- D64 third-round evidence (checked 2026-12-21 via live web search page excerpts unless noted;
  role 4/5 read quickjs-ng SECURITY.md full file; role 3 checked Bellard license page):
  - Locks/versions: Cargo Book `cargo-generate-lockfile`/`cargo-metadata`
    (https://doc.rust-lang.org/stable/cargo/commands/), Pixi lockfile
    (https://pixi.sh/latest/workspace/lockfile), uv resolution/sync/layout
    (https://docs.astral.sh/uv/concepts/projects/sync, https://docs.astral.sh/uv/concepts/resolution),
    Nix flake manual (https://github.com/NixOS/nix/blob/master/src/nix/flake.md),
    Bazel lockfile docs (https://bazel.build/reference/command-line-reference,
    https://bazel.build/external/extension).
  - QuickJS security/source: Bellard QuickJS (https://bellard.org/quickjs/,
    https://github.com/bellard/quickjs/blob/master/Changelog,
    https://github.com/bellard/quickjs/blob/master/LICENSE), quickjs-ng SECURITY/advisories
    (https://github.com/quickjs-ng/quickjs/blob/master/SECURITY.md,
    https://github.com/quickjs-ng/quickjs/security,
    https://github.com/quickjs-ng/quickjs/security/advisories/GHSA-m53g-qx47-3h38,
    https://github.com/quickjs-ng/quickjs/security/advisories/GHSA-52gx-967m-hxp3),
    public audit/issues (https://github.com/quickjs-ng/quickjs/issues/1902,
    https://github.com/quickjs-ng/quickjs/issues/2038), CVE-2025-46687
    (https://www.cve.org/CVERecord?id=CVE-2025-46687).
  - Probe purity/hermeticity/limits: CMake File API and FetchContent
    (https://cmake.org/cmake/help/latest/manual/cmake-file-api.7.html,
    https://cmake.org/cmake/help/latest/module/FetchContent.html), Bazel hermeticity
    (https://bazel.build/reference/glossary, https://bazel.build/basics/artifact-based-builds),
    QuickJS C API limits/random (https://bellard.org/quickjs/quickjs.html,
    https://quickjs-ng.github.io/quickjs/developer-guide/intro,
    https://github.com/quickjs-ng/quickjs/blob/master/quickjs.h), Starlark determinism
    (https://github.com/bazelbuild/starlark, https://starlark-lang.org/spec), Node permission
    model (https://nodejs.org/api/permissions.html).
  - Filesystem/archives: openat2 man page/Linux header
    (https://man7.org/linux/man-pages/man2/openat2.2.html,
    https://github.com/torvalds/linux/blob/master/include/uapi/linux/openat2.h), Rust
    cap-std (https://docs.rs/cap-std/latest/cap_std/fs/index.html,
    https://github.com/bytecodealliance/cap-std/blob/main/cap-std/README.md), Python tarfile/
    PEP 706/721/OWASP (https://docs.python.org/3/library/tarfile.html,
    https://peps.python.org/pep-0706/, https://peps.python.org/pep-0721/,
    https://cheatsheetseries.owasp.org/cheatsheets/Path_Traversal_Prevention_Cheat_Sheet.html),
    POSIX rename (https://pubs.opengroup.org/onlinepubs/9799919799.2024edition/functions/rename.html).
  - Scheduler/lifecycle: GNU Make jobserver
    (https://www.gnu.org/software/make/manual/html_node/Job-Slots.html,
    https://www.gnu.org/software/make/manual/html_node/POSIX-Jobserver.html,
    https://www.gnu.org/software/make/manual/html_node/Parallel.html), Ninja manual
    (https://ninja-build.org/manual.html), Linux cgroup v2
    (https://docs.kernel.org/admin-guide/cgroup-v2.html), PR_SET_CHILD_SUBREAPER
    (https://man7.org/linux/man-pages/man2/PR_SET_CHILD_SUBREAPER.2const.html), systemd.kill
    (https://www.freedesktop.org/software/systemd/man/latest/systemd.kill.html), GitHub
    Actions matrix/concurrency
    (https://docs.github.com/en/actions/how-tos/write-workflows/choose-what-workflows-do/run-job-variations,
    https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/control-concurrency).
  - Provenance/secrets/release guard: SLSA Provenance v1/attestations
    (https://slsa.dev/spec/v1.0/provenance, https://slsa.dev/spec/v1.0/attestation-model),
    in-toto Statement (https://github.com/in-toto/attestation/blob/v1.0/spec/v1.0/statement.md),
    Nix content address/NAR
    (https://nix.dev/manual/nix/development/store/file-system-object/content-address,
    https://nix.dev/manual/nix/latest/protocols/nix-archive), Git status porcelain/submodules
    (https://git-scm.com/docs/git-status, https://git-scm.com/docs/gitmodules), GitHub
    secret masking limits (https://docs.github.com/en/actions/reference/security/secure-use,
    https://docs.github.com/en/actions/reference/security/secrets).
  - CLI/schema/protocol precedents: MCP versioning/lifecycle/stdio
    (https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning,
    https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio,
    https://modelcontextprotocol.io/docs/learn/versioning), LSP base/cancellation/shutdown
    (https://microsoft.github.io/language-server-protocol/specifications/specification-current,
    https://github.com/Microsoft/language-server-protocol/blob/main/versions/protocol-2-x.md),
    BSP (https://build-server-protocol.github.io/docs/specification), JSON-RPC 2.0
    (https://www.jsonrpc.org/specification), OpenTelemetry schema/versioning
    (https://opentelemetry.io/docs/specs/otel/schemas,
    https://opentelemetry.io/docs/specs/otel/versioning-and-stability,
    https://github.com/open-telemetry/opentelemetry-configuration/blob/main/VERSIONING.md),
    Cargo external JSON messages (https://doc.rust-lang.org/stable/cargo/reference/external-tools.html).
  - Adapters/onboarding/CI: Cargo workspaces/features/build
    (https://doc.rust-lang.org/cargo/reference/workspaces.html,
    https://doc.rust-lang.org/cargo/reference/features.html,
    https://doc.rust-lang.org/stable/cargo/commands/cargo-build.html,
    https://doc.rust-lang.org/stable/cargo/commands/cargo-test.html), CMake out-of-source/
    presets/user interaction
    (https://cmake.org/cmake/help/book/mastering-cmake/chapter/Getting%20Started.html,
    https://cmake.org/cmake/help/latest/manual/cmake-presets.7.html,
    https://cmake.org/cmake/help/latest/guide/user-interaction/index.html), Pixi manifest/
    multi-env/GitHub Actions (https://pixi.prefix.dev/latest/reference/pixi_manifest,
    https://pixi.prefix.dev/latest/tutorials/multi_environment,
    https://pixi.sh/latest/integration/ci/github_actions,
    https://github.com/prefix-dev/setup-pixi), vcpkg CMake integration/chainload
    (https://learn.microsoft.com/en-us/vcpkg/users/buildsystems/cmake-integration,
    https://learn.microsoft.com/en-us/vcpkg/users/triplets), Conan CMake
    (https://docs.conan.io/2/integrations/cmake.html,
    https://docs.conan.io/2/reference/tools/cmake/cmakedeps.html), Nx graph/affected/commands
    (https://nx.dev/docs/features/ci-features/affected,
    https://nx.dev/docs/reference/nx-commands, https://nx.dev/docs/concepts/mental-model),
    Bazel BEP (https://bazel.build/remote/bep,
    https://bazel.build/reference/command-line-reference), GitHub JUnit/SARIF
    (https://docs.github.com/en/actions/tutorials/build-and-test-code/python,
    https://docs.github.com/en/code-security/concepts/code-scanning/sarif-files),
    GitHub CLI attestation verification (`--bundle`, `--custom-trusted-root`,
    `--repo`, `--signer-workflow`)
    (https://cli.github.com/manual/gh_attestation_verify), Docker buildx attestations
    (https://docs.docker.com/build/attestations/) (checked 2026-12-22).

## 12. Phase 0a Contract Closure (T0A-5)

This section closes the Phase 0a technical contract defaults delegated under LR4.
Architecture/external/license/cost decisions remain user-adjudicated (none were added by
T0A-5; attestation primary sources were verified and cited in §11; the D66 AgentsKit
license/pin item remains recorded in `docs/governance/agentskit-status.json`).

### 12.1 Versions and schemas

| Contract | Version field/value | Schema/registry | Evolution |
|---|---|---|---|
| Config `polyorch.toml` | `workspace.schema = 1` | `schemas/polyorch.schema.json` | strict closed schema; unknown keys rejected; breaking change bumps schema + `polyorch migrate` |
| Portable lock | `schemaVersion = 1` | `schemas/polyorch-lock.schema.json` | additive fields without semantic change; semantic change bumps version |
| Machine interface | `schemaVersion = 1` | `schemas/query.schema.json`, `schemas/events.schema.json`, `schemas/diagnostics.schema.json` | readers ignore unknown fields/events/enum values; additive only |
| Diagnostics registry | `schemaVersion = 1` (registry document) | `schemas/diagnostics.json` (98 initial codes) + `diagnostics.schema.json` `$defs.registry` | immutable codes; deprecation keeps `replacement` |
| Provenance/artifacts | `schemaVersion = 1` | `schemas/provenance.schema.json` | additive/unknown tolerance; breaking bump + migration |
| External plugin protocol | `protocolVersion = "1.0"` (frozen at G2a1/T2A1-1) | protocol tables in §12.5, `tests/contract/protocol/` | major/minor negotiation; see §12.5 |
| CLI/package version | `0.1.0` (`Cargo.toml` `[workspace.package]`) | `Cargo.lock` | SemVer; workspace requirement checked before run |
| Embedded script engine | QuickJS `2026-06-04` snapshot SHA-256 `b376e839b322978313d929fd20663b11ba58b75df5a46c126dd19ea2fa70ad2a` | `vendor/quickjs/` | pinned; lock records version+snapshot |

JSON Schema dialect: draft 2020-12 (`https://json-schema.org/draft/2020-12/schema`).
T0A-5 uses the stdlib subset validator `scripts/ci/validate-schemas.py` (supports
type/required/properties/additionalProperties/items/enum/const/pattern/min-max/
allOf/anyOf/oneOf/local `$ref`); T0B-1 may pin a full draft-2020-12 linter but must keep
the same validation results and fixtures.

### 12.2 Field spellings and defaults

- **Identifiers:** target/task/env/deps/exec/plugin ids and platform-set ids match
  `^[a-z][a-z0-9_-]*$`; canonical artifact refs are
  `artifact:<target>/<artifact-id>` where `<artifact-id>` matches
  `^[A-Za-z0-9._-]+(/[A-Za-z0-9._-]+)*$` with no empty segment and no `..` segment.
- **Config schema:** top-level tables are exactly `workspace`, `defaults`, `targets`,
  `env`, `deps`, `exec`, `tasks`, `platform_sets`, `plugins`. `workspace` requires
  `name`, `schema=1`, `polyorch` semver requirement (optional `version`);
  `defaults` allows `env`, `exec`, optional `deps`, optional `platform_set`; targets use
  `env`/`exec`/`deps` binding ids, tasks use `env_binding`/`exec_binding`/`deps_binding`
  (never colliding with the literal task `env` map); `platforms` and `platform_set` are
  mutually exclusive; `requires_host` is a canonical platform id. Each field name matches
  `schemas/polyorch.schema.json` exactly.
  Target selectors are adapter-validated native names only: CMake `preset`/`native_target`,
  Cargo `package`/`profile`/`features`/`all_features`/`no_default_features`; raw
  compiler/linker flags are rejected. `requires_host` is one of the canonical platform
  ids. Task kinds are `native`, `copy`, `link`, `exec`, `group`; copy/link destination
  `to` is the declared output (generic `outputs` rejected for copy/link); copy/link
  fields are `from` (string or array for copy, string for link), `to`, `exclude`
  (copy), `replace`, and `mode` (`symlink|hardlink`, link). `exec` is XOR `command`
  (non-empty argument array) or `script` + `runtime = "js"` + optional literal `args`.
  `plugins.<id>` fields are `kind` (`adapter|environment|dependency|execution`),
  `command` (non-empty array), optional `env`, `pass_env`, `secrets`.
- **Limits durations/sizes:** duration grammar `^[0-9]+(ms|s|m|h)$`; size grammar
  `^[0-9]+(B|KiB|MiB|GiB)$` (binary multiples: KiB=1024, MiB=1048576, GiB=1073741824).
  JS defaults: time `60s`, memory `256MiB` (268435456 bytes), stack `1MiB` (1048576
  bytes), ticks `10000000` positive integer interrupt-callback polls, log buffer
  `16MiB` (16777216 bytes). Task `timeout` overrides the JS time default; `limits`
  overrides individual JS fields. Copy/link glob dialect is `/` separated `*`, `**`,
  `?`, `[chars]`, case-sensitive on Linux v1; no brace/extglob; patterns starting
  with `/` or containing `..` segments are rejected (`POLYORCH_TASK_GLOB_ESCAPE`).
- **Lock shape:** lock fields are exactly those in `schemas/polyorch-lock.schema.json`
  (`schemaVersion`, `generatedBy`, `inputDigests`, `platforms.<id>.{targetGraphDigest,
  targets, adapters, providers, tools, environment, artifactPlan, plugins?}`); the
  optional `plugins` array records logical plugin identity (`id`, `kind`, `name`,
  `version`, `protocol`, optional `commandDigest`) while local executable path/digest
  stays in local-state/provenance. Digests are
  `sha256:<64 lowercase hex>`. Canonical JSON is RFC 8785 JCS over the resolution
  projection = the lock document **excluding top-level `generatedBy`**; pretty output
  is 2-space JSON + trailing newline; identity comparison uses the JCS projection.
  Host paths/executable digests/output content digests are forbidden in the lock
  (`POLYORCH_LOCK_HOST_PATH_FORBIDDEN`, `POLYORCH_LOCK_OUTPUT_DIGEST_FORBIDDEN`).
- **Local state shape (`.polyorch/local-state.json`, gitignored, never in lock):**
  `{"schemaVersion":1,"platform":"<id>","tools":[{"name","version","path","sha256",
  "source":"host|managed"}],"providers":[{"id","kind":"env|deps|exec","manifestPath"?,
  "lockPath"?,"lockDigest"?,"verified":bool,"locked":bool}],"plugins":[{"id","kind",
  "path","sha256"}],"updatedAt":"<RFC3339 UTC>"}`; no secret values. Provenance in
  `.polyorch/runs/<run-id>/` follows `provenance.schema.json`; `origin` is one of
  `dev|release|unverified`.
- **Platform prerequisites + ELF scanner:** prerequisite object fields are `libc`
  (`glibc|musl|static`), `glibc_min` (`^[0-9]+\.[0-9]+$`, PEP 600 2-component),
  `libstdcxx_min` (`^(GLIBCXX|CXXABI)_[0-9]+\.[0-9]+(\.[0-9]+)?$`),
  `linux_kernel_min` (`^[0-9]+\.[0-9]+(\.[0-9]+)?$`), optional `distro_constraint`
  `{id, version_min?, version_max?}` where `id` matches
  `^[a-z0-9][a-z0-9._-]{0,63}$` and versions match `^[0-9][0-9A-Za-z._-]*$`;
  `version_min` is inclusive and `version_max` exclusive on numeric dot-segment
  comparison. Canonical platform ids are `linux-x64`, `linux-arm64`, `macos-x64`,
  `macos-arm64`, `windows-x64`, `android-arm64`, `ios-arm64`. Parser/validator lives
  in `polyorch-core::platform`; the ELF scanner is an in-tree minimal ELF64
  little-endian parser in `polyorch-core::elf` (no external crate) handling
  `e_machine` (x86_64=62, aarch64=183), `PT_INTERP` (static/musl/glibc detection), and
  GNU `verneed` symbol-version maxima for `GLIBC_`/`GLIBCXX_`/`CXXABI_`. Non-ELF policy:
  binary artifacts with declared libc/ELF prerequisites fail
  `POLYORCH_PLATFORM_NON_ELF_REJECTED`; non-ELF files without prerequisites are
  accepted and not probed.
- **Release guard flags/markers:** dev override precedence is CLI `--source` >
  `POLYORCH_DEV_SOURCE` > `.polyorch.local.toml` > normal; any dev override under
  `--locked`/`--frozen` fails usage exit 2 (`POLYORCH_FROZEN_DEV_OVERRIDE_REJECTED`).
  Release guard runs `git status --porcelain=v2 -z --untracked-files=all
  --ignore-submodules=none` at start and end; the end check ignores declared output
  paths, `.polyorch/` and gitignored files while still requiring tracked config/lock/
  task scripts/plugin executables to be unchanged from HEAD and `polyorch.lock` to
  match (`POLYORCH_RELEASE_*`). Origin marker: `release` only when start/end guards
  pass, an exact tag exists (`git describe --exact-match --tags HEAD`), the lock
  matches, and no dev override is active; `unverified` when no git repository exists;
  otherwise `dev`. `--jobs N`/`--keep-going`/`--event-schema-version` are Phase 2
  flags; v1 rejects `--jobs >1` and unimplemented flags with exit 2.
- **Local dev override shape (`.polyorch.local.toml`, gitignored):** minimal closed
  table with top-level `source = "<path>"` only (workspace-relative or absolute path to
  a local PolyOrch source/build; unknown keys rejected); precedence CLI `--source` >
  `POLYORCH_DEV_SOURCE` > this file > normal; rejected with exit 2 under `--locked`/
  `--frozen` and never modifies manifest/lock; provenance origin is marked `dev` with
  commit/dirty state.

### 12.3 CLI grammar summary

Selectors: `target:<id>`, `target:<id>#<verb>` (`verb` in `build|test|pack|clean|run`,
default `build`), `task:<id>`, `artifact:<target>/<artifact-id>`, or bare `<id>` when
unique across targets and tasks (otherwise `POLYORCH_CONFIG_AMBIGUOUS_SELECTOR` exit 2).
Global flags: `--json`, `--locked`, `--frozen`, `--platform <canonical-id>`,
`--manifest <path-to-polyorch.toml>`, `--dry-run`, `--no-color`, `--verbose`,
`--source <path>`. `--locked` + `--frozen` together is usage exit 2. `--dry-run` is a
read-only `plan` alias and never executes project code. Query JSON commands use
kebab-case `command` values: `graph`, `list`, `describe`, `plan`, `doctor`,
`env-show`, `artifacts`, `explain`, `dependents`, `schema`, plus leaf `fs-copy` and
`fs-link`. Exit codes follow §7.3 (0 success/success_with_skips, 1 failure/cancel/
timeout/internal panic, 2 usage/config/schema/lock/frozen/tool/platform-prerequisite,
3 valid-but-unsupported capability with no task executed).

### 12.4 Diagnostics areas and initial registry

AREAs are the fixed 12: `CONFIG`, `LOCK`, `FROZEN`, `TOOL`, `PLATFORM`, `ADAPTER`,
`PROVIDER`, `TASK`, `PROVENANCE`, `RELEASE`, `USAGE`, `INTERNAL`. Code format is
`POLYORCH_<AREA>_<SLUG>` (uppercase ASCII). The 98 initial codes are registered in
`schemas/diagnostics.json` (`schemaVersion: 1`, `codes` array of registry entries);
`diagnostics.schema.json` validates both the emitted diagnostic object and the
registry. Emitted diagnostics always use a registry code; registry/emitted-code
coverage is checked by T0B-2/T1A-10 (no ad-hoc codes).

### 12.5 External protocol tables (frozen at G2a1/T2A1-1)

The checked-in tables (`tests/contract/protocol/tables.json`) hold the complete machine
method/event/error/limit/config table; the normative summary follows.

- Version: `protocolVersion` matches `^[0-9]+\.[0-9]+$`; this version defines `"1.0"`,
  supported list `["1.0"]`; client `initialize` lists `supportedProtocolVersions` in
  preference order, server picks the first item it supports, else responds
  `UnsupportedProtocolVersion` listing supported versions and terminates.
- Methods: common `initialize`, `initialized`, `shutdown`, `exit`, `doctor`,
  `explain`, `$/cancelRequest`; plugin events `$/event`. BuildAdapter:
  `adapter/probe`, `adapter/graph`, `adapter/plan`, `adapter/run` (verb in
  `build|test|pack|clean|run`; clean/run go through `adapter/run`, no separate
  `adapter/clean`), `adapter/artifacts`. EnvironmentProvider: `env/probe`,
  `env/resolve`, `env/lockIdentity`, `env/materializeLocked`, `env/verifyLocked`.
  DependencyProvider: `dep/probe`, `dep/resolve`, `dep/materialize`,
  `dep/lockIdentity`, `dep/explain`. ExecutionProvider: `exec/probe`, `exec/run`,
  `exec/cancel`.
- Error codes: standard JSON-RPC `-32700` Parse error, `-32600` Invalid Request,
  `-32601` Method not found, `-32602` Invalid params, `-32603` Internal error;
  application codes `-32001..-32007` lie outside the JSON-RPC reserved/pre-defined
  range `-32768..-32000`, inside the implementation-defined server-error range
  `-32000..-32099` (JSON-RPC 2.0 spec https://www.jsonrpc.org/specification):
  `-32001` RequestCancelled,
  `-32002` UnsupportedProtocolVersion, `-32003` NotInitialized, `-32004`
  CapabilityUnavailable, `-32005` Timeout, `-32006` PluginCrashed, `-32007`
  ProtocolViolation. `error.data` is `{diagnostic?: <diagnostic object>, pluginCode?:
  number|string, retryable?: boolean}`; plugin raw codes stay in `pluginCode`.
- Limits/transport: newline-delimited UTF-8 JSON-RPC 2.0 over stdio; stdout is
  protocol-only; stderr is drained to EOF and captured redacted up to 1 MiB
  (`maxStderrBytes`) so a chatty plugin cannot block or break the pipe; batch requests
  and plugin→core requests are rejected (reverse requests get MethodNotFound); max
  inbound message line (excluding trailing LF) 16777216 bytes with a bounded reader that
  stops at limit+1 even without LF; max in-flight requests 64; bounded event buffer
  4096 and read queue depth 256 (backpressure); default per-request timeout 60 s
  (core-configured); cancel grace 2 s then SIGKILL of the plugin process tree; shutdown
  wait 5 s; `exit` notification exits 0 only if `shutdown` was received, else 1; after
  `shutdown` only `exit` is accepted (requests get ProtocolViolation); `shutdown` must
  return null and errors/timeouts/EOF/nonzero exit fail the lifecycle.
- Events/cancellation/core ownership: `$/event` notifications carry
  `{requestId, event}` where `event.type` is exclusively
  `taskStarted|taskLog|taskDiagnostic|taskArtifact|taskFinished`; events outside an
  active request, with mismatched `requestId`, after a response, above the 4096 event
  buffer, or with forbidden types (`runFinished`/release/core lifecycle) fail with
  ProtocolViolation. Plugin payloads are rebuilt from per-type allowlists and redacted:
  taskLog stream/text; taskDiagnostic diagnostic with `pluginCode` (plugin code moved out
  of the core `code` namespace; `POLYORCH_*` codes rejected), severity (default `error`),
  message, optional help/target/task/related/detail (unknown top-level diagnostic keys
  and nested spoof fields dropped; `detail` is redacted free-form JSON); taskArtifact
  id/kind/locator/mediaType where locator
  must be a canonicalized workspace-confined relative path and core recomputes the digest
  (classification `core-computed`, plugin-supplied digest ignored; no locator strips
  digest and classifies `plugin-reported`); taskFinished status/durationMs (exitCode
  dropped). Records are stored in the internal wrapper
  `{seq, requestId, source: "plugin-reported", event}` with per-client `seq` (not
  machine NDJSON; authoritative NDJSON/global `seq`/timestamps/artifact-id rehoming are
  emitted only by the core event sink when plugin task dispatch is wired later).
  `$/cancelRequest {id}` leaves a cancelled request with exactly one response
  (RequestCancelled or a completed-result race); late/unknown response ids are ignored;
  timeout sends cancel, waits cancel grace, then kills the plugin process tree;
  crash/EOF/protocol errors kill the process tree before returning. Error mapping: every
  JSON-RPC/transport/protocol failure surfaces as core diagnostic
  `POLYORCH_INTERNAL_IO_ERROR` with detail `{pluginProtocolCode, pluginCode?, retryable?}`;
  `pluginCode` is number|string (strings redacted, invalid types become null),
  `retryable` boolean only, plugin `error.data.diagnostic` objects are ignored, and
  message/detail strings are redacted.
- Plugin config/pinning: `[plugins.<id>]` requires `kind` and non-empty `command`
  argument array executed directly (no shell expansion); `command[0]` must be an
  explicit local path (no implicit PATH lookup, no URL/auto-download); optional
  `env`/`pass_env`/`secrets` allowlists form a clean launch environment; lock records
  logical identity (`id/kind/name/version/protocol/commandDigest`) and
  `.polyorch/local-state.json` records host `plugins[] {id,kind,path,sha256}`;
  `--locked`/`--frozen` verify local executable digests without downloading or
  rewriting lock/local-state, require lock `commandDigest`, reject missing/malformed
  local-state records and digest/commandDigest mismatches, and the release guard treats
  workspace-relative plugin executables as tracked protected inputs. `plan`/`--dry-run`
  surface configured plugins in the query schema plan data with
  `trust=code-execution`, `executionBoundary=external-plugin`, `executed=false` and
  never spawn plugin processes.

### 12.6 Benchmark protocol

A benchmark artifact is JSON with `schemaVersion = 1`, `scenario` in
`targets-100|targets-1000|targets-10000` (10^2, 10^3, and 10^4 synthetic targets), `mode`
(`cold|warm`), `repeats` (>=5), `measurements` array per repeat with
`graphMs`, `planMs`, `peakMemoryBytes` (including child processes), and recorded
context `commit`, `polyorchVersion`, `hardware` (`cpuModel`, `logicalCpus`,
`memoryBytes`), `os` (`name`, `version`, `arch`, `kernel`), `runner` (`kind`, `label`,
`image`), `toolchain` (`rust`, `quickjs`). Statistics per scenario/mode are
`medianMs`, `minMs`, `maxMs`, `medianPeakMemoryBytes`. Cold means a fresh process per
repeat after removing transient `.polyorch/` state; warm means repeats after one
warmup invocation with state intact. The checked-in baseline carries its SHA-256 and
invalidation rule (re-baseline when commit, runner/image, toolchain, or measured
scenario changes); numeric SLO/regression thresholds require the T3-9 ruling. T0B-4 materializes the machine-readable schema (`tools/bench/protocol.schema.json`)
and harness fixture; placeholder mode emits a schema-valid record with
`placeholderRecord: true` and zeroed measurements; T1B-3 records the baseline artifact.

### 12.7 Draft validation and closure

`python3 scripts/ci/validate-schemas.py` validates the six schema files plus
`diagnostics.json` and 64 representative valid/invalid fixtures at G0a (T0B-1 expands the corpus to 82) under
`tests/fixtures/schema/`. Phase 0b T0B-1..T0B-4 freeze the schemas/registry/CLI/
protocol skeleton/benchmark schema; no placeholder fields remain. The §12.1a closure
ledger in `PLAN.md` records owner/resolved-value/evidence per G0a item and the
fresh-context review record lives at `docs/governance/t0a5-contract-review.md`.
