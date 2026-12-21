# PolyOrch Next-Generation Implementation Plan

| Field | Value |
|---|---|
| Status | Tracked implementation plan for the replacement line; proposal, not started |
| Date | 2026-12-18 (D65 revision 2026-12-21) |
| Decision basis | D56 (ten adjudications), D57 (ecosystem integration model), D58 (script/runtime policy), D60 (expert-panel review adjudications), D61 (remaining open-item adjudications), D62 (second-round adjudications), D64 (third-round expert-panel adjudications), D65 (contributor bootstrap/onboarding) |
| Companion docs | [ARCHITECTURE.md](./ARCHITECTURE.md), [DESIGN.md](./DESIGN.md), [WHITEPAPER.md](./WHITEPAPER.md) |

## 1. Goal and Boundary

Build the next-generation PolyOrch as an independent Rust workspace orchestrator replacing
the current CMake helper surface on a new development branch, with no compatibility layer
and no sunk-cost carry-over. The core stays a thin orchestration layer: native build
systems, package managers, toolchains, and container engines remain authoritative.

Inherited invariants: pin build-affecting inputs in repo; bridges discover/derive/forward
never transcribe; single native build authority; zero intrusion; optional-missing degrades
with prompt while suspicious toolchains fail hard and capability gaps never silently pass;
do not reimplement engines.

Explicit non-goals for v1: compatibility with old `cmake/` embedding APIs; external plugin
protocol; vcpkg/Conan/Docker/Podman/conda providers; adapters beyond Cargo, CMake, process;
macOS/Windows/other architectures; TUI/Web/VS Code UI; task result caching, affected
analysis, remote execution, CAS/Bundle distribution, SBOM, signing; external
Python/Node/Lua orchestration script runtimes; Starlark config macros (backlog);
Pkl/CUE/Jsonnet/Nix. Embedded QuickJS JS scripts ARE in v1 (D62/S1): `runtime = "js"` is
the single core script stack; native build tools/packagers remain environment-provided.

## 2. Decision Baseline (Applied)

| Area | Ruling | Implementation consequence |
|---|---|---|
| CLI name | A: `polyorch` | No `porch` alias; package/brand consistent |
| Docs | B: English under `docs/plans/next-gen-orchestrator/` | WHITEPAPER + PLAN + ARCHITECTURE + DESIGN |
| Product form | Direct replacement, new branch | No legacy compat shim; old CMake surface not ported as first-class path |
| Config boundary | A: TOML connections only | Native manifests remain sole configuration truth |
| MVP scope | A: minimal vertical slice | Cargo/CMake/process + Pixi + JSON graph/plan/doctor/list/describe + lock/frozen + prebuilt checksum release + minimal provenance |
| External protocol | A: JSON-RPC 2.0 over stdio (newline-delimited) | External adapters/providers later; DAP/LSP/BSP/BEP/MCP reference only |
| Release | A: prebuilt binaries + SHA-256 + version pin/wrapper | First tag `v0.1.0`; Linux x64; signing/channels later |
| Platform/provider | A: Linux x64 + Pixi only in v1 | Others via explicit later scope ruling |
| Extension faces | A/D57: four faces; coupled suites vs orthogonal providers | BuildAdapter, Toolchain/EnvironmentProvider, DependencyProvider, ExecutionProvider; first-party Rust traits, third-party JSON-RPC; xmake/xrepo lens only; Colcon wrapped |
| License | B: MIT OR Apache-2.0 | New branch adds `LICENSE-APACHE`, `LICENSE-MIT`, `Cargo.toml` SPDX expression |
| Script/runtime | D62/S1 (supersedes D58 script-runtime parts): embedded QuickJS single JS stack; single operation registry; no external Python/Node/Lua orchestration runtime; Starlark backlog | Self-contained release binary (vendored C/FFI build-time); JS/ES module tasks via `runtime = "js"`; built-in copy/link exposed to TOML/leaf CLI/JS host; isolated same-binary runner with limits |

### 2.1 Expert-panel adjudications (D60, user-adjudicated one by one)

| # | Decision | Ruling | Consequence |
|---|---|---|---|
| 1 | Locked/frozen modes | A: `--locked` asserts lock unchanged, allows locked provisioning; `--frozen` = locked + no network/downloads/installs/writes, hermetic only (historical D60; superseded by D64 #2: host v1 never claimed OS-hermetic) | Fresh CI: `env install --locked` then `--frozen`; dev overrides rejected in both |
| 2 | Lock content/canonicalization | A: lock stores resolution/plan only, artifact digests go to provenance/artifacts; RFC 8785 JCS canonical hashing; reformat-invariant comparison | Lock stable across rebuilds; provenance carries output digests |
| 3 | Config bindings/platforms/refs | A: explicit `env`/`deps`/`exec` bindings or `[defaults]`; canonical platform table; typed `needs` refs with cycle detection | No implicit filename/platform matching; multi-env per platform supported |
| 4 | Task/script security | A: confined copy with symlink/overwrite rules; no implicit shell; default clean env; `pass_env`/`secrets` allowlists with redaction; fixed precedence; release guard | Safe reproducible tasks; no implicit hooks; secrets values never recorded |
| 5 | Tool/provider bootstrap | A: host PATH first (v1 records path/version); explicit `polyorch tool install` managed store Phase 2 (pinned/checksum, never implicit); frozen requires hermetic preinstalled state (historical D60; superseded by D64 #2: locked/verified state, host not OS-hermetic; system/non-hermetic rejected) | No bundled tools; locked allows non-hermetic marked; frozen rejects it |
| 6 | Release/version contract | A: v1 SHA-256 integrity only (not authentication); Phase 2 attestations/signing; `.polyorch-version` exact; wrapper cache/atomic/offline; `.polyorch.local.toml` precedence; semver `polyorch` requirement + exact `schema`, no auto-migrate | Honest v1 security posture; deterministic wrapper/version behavior |
| 7 | External protocol | A: Phase 1 internal seam + fake fixtures; Phase 2 entry gate freezes protocol spec; explicit cancellation/no batch/no reverse requests/size/timeout/crash/seq/backpressure/error-code rules | Stable third-party protocol before exposure |
| 8 | Scheduler and CLI contract | B: v1 sequential deterministic topological execution (native internal parallelism preserved); Phase 2 `--jobs N` opt-in; strict query JSON/execution NDJSON/diagnostic object/exit codes 0-3/dry-run/ordering | Stable machine interface and no nested parallelism oversubscription |

### 2.2 Remaining open-item adjudications (D61, user-adjudicated one by one)

| # | Decision | Ruling | Consequence |
|---|---|---|---|
| R1 | Branch/repository topology | A | Same repo long-lived branch (working name `next`); keep history/governance assets, remove old product tree on new branch; old line maintenance-only (safety/blockers); v0.1.0 switch default + archive tag/migration guide; no compat layer |
| R2 | Managed tool store | A | Narrow catalog: `pixi`, optional `uv` only; built-in pinned catalog (version/platform -> official URL + SHA-256) shipped with PolyOrch; explicit `tool install <name>@<version>` only, mirror must match digest; cache atomic/locked, `tool list/verify/remove`; lock records source/path/digest (host tool digest too); `--frozen` verifies/never installs; no implicit tool download |
| R3 | Release trust & channels | A | GitHub Artifact Attestations (OIDC/Sigstore, SLSA Build L2, offline verify) + Immutable Releases primary; wrapper optional verify/print command; cosign/minisign only on non-GitHub/offline need; channels: v1 Releases → 2a attestations + optional Docker digest image → 2b one channel at a time on demand (Homebrew own tap, Scoop/winget, Pixi/conda-forge, apt, cargo/npm/PyPI wrappers) with documented owner/credentials/rollback |
| R4 | Phase 2 parallel scheduler | A | `--jobs N` (default 1) bounded deterministic; topo+lexicographic queue, global seq; declared-output overlap/nesting serialized + diagnostics, task `exclusive = true`; fail-fast cancels siblings/process trees, `--keep-going` independent continuation/dependent skip; per-task log isolation, `[taskId]`/`--output=group`, bounded queues; `supports_job_hint` receives `max(1, floor(N/active))`; adapters without hint keep native defaults documented; event/exit schema unchanged |
| R5 | Diagnostics & schema evolution | A | Immutable string codes `POLYORCH_<AREA>_<SLUG>` fixed areas; registry `schemas/diagnostics.json` + generated docs + CI gate; message mutable/code stable; four independent integer schema versions (toml `schema`, lock `schemaVersion`, query/event/diagnostic `schemaVersion`); same major additive-only (consumers ignore unknown), breaking requires major/version bump + migration/dual-emit; explicit `polyorch migrate`, no auto-edit |
| R6 | Phase 2 priority & Phase 3 triggers | A | Phase 2: 2a protocol/vcpkg/Conan/Docker/Podman/tool store/`--jobs`/attestations + first channel; 2b adapters by real fixture order Python→Node→dotnet→Gradle→Flutter→SwiftPM→Colcon (LuaRocks only real rockspec, xrepo only real demand); 2c platforms Linux arm64→macOS→Windows only with CI runner verification; Phase 3 each item requires measured trigger + ruling (cache/affected/remote/WASM/offline mirrors/SBOM/Starlark/Bazel eval); benchmark 100/1000/10000 targets before setting performance targets |

### 2.3 Second-round adjudications (D62, user-adjudicated one by one)

| # | Decision | Ruling | Consequence |
|---|---|---|---|
| S1 | Script stack and atomic operations | A (revised to embedded QuickJS) | Single JS script stack: pinned vendored QuickJS statically linked in PolyOrch, same-binary isolated runner/limits, JS/ES modules (`runtime = "js"`); no external Python/Node/Lua orchestration runtime, no Boa; built-in `copy` + new filesystem `link` ops with one Rust registry exposed as TOML tasks, leaf CLI (`polyorch fs copy` / `polyorch fs link`), and generated JS host bindings (`polyorch.fs.*` + `.d.ts`); no duplicate maintained script libraries; host API workspace-confined fs/task context only, no arbitrary shell/child-process binding; packaging/compiler link delegated to native tools/adapter tasks; script engine version/script digest/env/input/output in provenance; `--frozen` needs no interpreter download |
| S2 | Bundle/CAS/cache scope | A | v1 has no task cache, CAS, Bundle export/import, CacheBackend/BundleStore; Bundle+CAS are Phase 3 candidates with measured triggers + new ruling; lock still never stores output content digests; future Bundle needs separate schema/trust/attestation/platform-prerequisite/licensing/GC design; no bypass of R3/R2 boundaries |
| S3 | TUI/Web/IDE/MCP clients | A | v1 CLI + single-JSON queries + NDJSON events/diagnostics/exit codes only; TUI is Phase 2 thin client after contract stability (no views for nonexistent features), MCP before dedicated IDE plugin, IDE thin CLI/JSON adapter (no DAP), Web deferred; future serve loopback/read-only with token/auth for writes; clients never own subprocesses/credentials; no LSP/debugger/full Docker UI |
| S4 | Platform IDs and structured prerequisites | A + Linux binary compatibility model | Keep canonical `os-arch` IDs; no arch-first rename; no loongarch/riscv64 before CI evidence; optional additive prerequisites (`libc: glibc|musl|static`, `glibc_min`, `libstdcxx_min`, optional kernel/distro/macOS/MSVC) beside ID; distro names never in platform IDs; Phase 2c/3 host/ELF validation before execution/import; glibc `(major,minor)` PEP 600 comparison, libstdc++ symbol-version check, static/musl rules, explicit PLATFORM diagnostics; release metadata records measured baseline + old-glibc smoke test; no glibc bundling |
| S5 | Toolchain resolution/managed tools | A | Keep explicit `[env.*]` binding + host-first discovery; Phase 2 narrow managed store `pixi`/optional `uv` only; no `mode = auto|managed|system|path`, no implicit adapter-default discovery, no core delegation to rustup/mise/proto, no managed compilers/engines/plugins, no toolchain Bundle; lock source/path/digest, frozen verify-only |
| S6 | Dependency authority/config schema | A | Native manifests own project-internal deps/locks only; cross-target edges explicit typed `needs`; no manifest auto-inference of cross-target edges; reject `[workspace] members`, singular `[target.*]`, untyped mixed `deps`, target-level `outputs`, TOML condition/variable interpolation; stay static TOML + deterministic matrix/template (matrix/template superseded by D64 #4 named `platform_sets`); `why`/`explain` don't promise cache-miss before cache exists |

### 2.4 Third-round adjudications (D64, user-adjudicated one by one, 2026-12-21)

| # | Decision | Ruling | Consequence |
|---|---|---|---|
| 1 | Lockfile portability and identity | A | Committed `polyorch.lock` stores portable resolution only (per-platform sections, logical tool/env/provider identities, concrete QuickJS version/commit, declared-input digests, informational CLI/adapter versions excluded from identity); host paths/executable digests go to local state/provenance; manifest inputs and comparison fields explicit |
| 2 | Frozen/hermetic and probe purity | A | Three honest tiers (locked resolution / PolyOrch no network/install/write of lock-env / sandboxed hermetic only later); `plan`/`--dry-run` only read-only probes, configure is explicit; native offline flags and Pixi/Cargo/CMake mappings explicit; `--frozen` allows outputs/logs/provenance; `system` only if explicitly locked, never silent substitution |
| 3 | Artifact handoff and provider composition | A | One artifact ref grammar and verb set; explicit producer locator + consumer binding; typed provider contribution protocol (env deltas/toolchain/prefix/lock identity) with conflict diagnostics; built-in copy/link always host-side; containers see workspace mount |
| 4 | Config schema v1 completion | A | Closed schema: no free-form metadata (typed non-build labels only), single provider per binding with multiple named bindings, platform sets replace matrix magic, add requires_host/timeout/exclusive/limits/group/native/process fields and adapter-declared selectors; all examples validate |
| 5 | v1 adapter/provider contracts | A | Normative capability cards and trait semantics (readonly vs configure probe, cancellation, events/logs, limits, secrets, contributions, bounded jobs); CMake out-of-tree enforced/native selectors/File API lifecycle; Cargo package/profile/feature selectors + JSON messages + mode flags; process manifest reuses task schema; Pixi manifest/lock/environment binding fields |
| 6 | QuickJS source, pin, security, notices | A | Pin official Bellard QuickJS 2026-06-04 snapshot with digest/license/patches; disable bytecode and std/os modules; own update/CVE-response/fuzz+ASan policy; third-party notices in releases; runner is resource/fault isolation, not a security sandbox |
| 7 | JS host API and runtime contract | A | Minimal complete `polyorch.fs` (copy/link shared registry + read/write/mkdir/readDir/stat/remove/rename; read workspace-confined, writes only declared outputs), read-only task context, logs/failure mapping, relative workspace-only ES module loader, deterministic clock/random/TZ, default limits (time/memory/stack/log), generated .d.ts |
| 8 | Filesystem safety and archive extraction | A | fd-relative confinement (`openat2`/dirfd fallback), reject special/multi-link files, defined symlink/glob/metadata rules, atomic replace only file/symlink/empty dir (non-empty fails), secure allowlist archive extraction into private 0700 temp then atomic move for tool store/wrapper, cache permissions/reverify |
| 9 | Scheduler and execution lifecycle | A | Deterministic plan and per-task event order only (parallel cross-task order not fixed); persistent token pool + GNU jobserver + bounded-adapter capability instead of snapshot hint; unknown outputs/exclusive serialization; timeout/cancel TERM-grace/KILL, process group+subreaper+cgroup optional; fixed 0-3 exit/status matrix incl. partial SKIP and platform boundaries; workspace single-writer lock; private per-run dirs; bounded event/log backpressure preserving lifecycle events |
| 10 | Provenance, artifacts, secrets, release guard | A | Dedicated provenance/artifact schema+version written by core in private run dir; canonical tree SHA-256 spec (sorted paths/types/exec bit/content/symlink target, no timestamps/owner); core recomputes, adapters/plugins untrusted; secrets precedence + missing pass_env fails + best-effort streaming literal redaction with stated limits; release marker requires exact git porcelain-v2 clean checks at start/end, tracked config/lock/scripts, no dev overrides, lock match; local provenance not signed |
| 11 | CLI, machine contract, schema/diagnostics inventory | A | Four contracts/version fields and schema files (config schema, lock schemaVersion, machine interface query/event/diagnostic schemaVersion, provenance/artifact schemaVersion); unified selector grammar and complete commands/flags incl. clean/env install/leaf fs; query single JSON even on failure, execution NDJSON ending runFinished; diagnostic object/registry aligned with help/remediation; strict config unknown keys vs additive machine tolerance matrix |
| 12 | External plugins and JSON-RPC protocol | A | `[plugins.<id>]` table (kind/command/clean env/secrets allowlist), explicit no-PATH/no-download, lock/provenance identity+digest verification, trust=code execution (no host sandbox), plugin metadata untrusted/core recomputes; full four-face method/notification/error/cancel/lifecycle/version/limits spec; four-face fake fixtures + negative tests required for freeze gate |
| 13 | Phase sequencing, scope, measurement, governance | A | Phase 0 split 0a decisions/basis -> 0b freeze gate; Phase 1 split 1a core slice -> 1b release/adoption; add init/doctor/log controls/dependents query/cache-key descriptor; fresh-CI pinned setup-pixi docs; unconditional old-glibc pinned-image smoke; Phase 2 split 2a-1 protocol -> 2a-2 providers/store/parallel/attestations/SARIF+JUnit exporters, MCP then TUI then IDE; Phase 3 opt-in export/metrics definitions + benchmark protocol; docs single-source + CONTRIBUTING/SECURITY/DCO/license transition/credential backup |

### 2.5 Contributor bootstrap and onboarding (D65, user-directed, 2026-12-21)

| # | Decision | Ruling | Consequence |
|---|---|---|---|
| B1 | Single repository bootstrap and flags | A+ single root `bootstrap.sh` for v1 Linux x64 (no `.bat`/`.ps1` until Windows CI in Phase 2c); `-h`/`--help` side-effect-free exit 0; unknown arg exit 2; failure exit 1; flags `--mirror cn`, `--release`, `--install-compiler`, `--no-install-compiler` | Users of released binaries need no Rust/C compiler; `polyorch init`/`doctor` stay product commands; old-line governance `bootstrap.sh` not carried |
| B2 | Compiler, Rust, mirrors, isolation | A+ system compiler: probe `CC`/`cc`/`gcc`/`clang` with compile+link test; missing -> per-distro package-manager command, interactive prompt default Y via root/sudo, non-interactive only with `--install-compiler` (default no mutation), `--no-install-compiler` forbids writes; no system upgrade/rc/Cargo-config writes; reuse existing virtual env/`CC`; no built-in Zig/Pixi/Nix; Dev Container optional docs. Commit `rust-toolchain.toml`, `Cargo.lock`, MSRV; pinned rustup-init version+SHA-256; `--mirror cn` invocation-scoped (TUNA rustup + RsProxy sparse crates), never writes user/repo Cargo or shell config | vcpkg-style thin bootstrap with consent-based auto-install; repo dev tooling separate from `--frozen`/D62-S5 no-implicit-download runtime rules; optional Dev Container is zero-host-change path |

## 3. Delivery Dependency Graph

```text
Phase 0a: branch/license/workspace/QuickJS vendor + bootstrap.sh/rust-toolchain/Cargo.lock
          + open-field decisions + docs cleanup
    |
    v
Phase 0b: schema/diagnostic/CLI/protocol freeze gate (golden + example + fixtures)
    |
    +--> Phase 1a: core model/graph/adapters/Pixi/lock/tasks+JS/provenance/CLI/lifecycle + tests
    |        |
    |        v
    |   Phase 1b: init/doctor/logs/dependents + release/wrapper/notices + old-glibc smoke
    |              + benchmark baseline + fresh-CI/bootstrap onboarding docs + migration guide + docs cleanup
    |        |
    |        v
    |   v0.1.0 release
    |
    +--> Phase 2a-1: external protocol spec + four-face fake fixtures/negative tests
    |        |
    |        v
    |   Phase 2a-2: vcpkg/Conan + Docker/Podman + narrow managed store + parallel jobserver
    |              + attestations/first channel + SARIF/JUnit exporters + conda
    |        |
    |        +--> Phase 2b: language adapters by real fixture order
    |        +--> Phase 2c: Linux arm64 -> macOS -> Windows (CI-owned runners) + prerequisites
    |        +--> cross-cutting: MCP first (after 2a-2 contract stability), TUI thin, IDE thin, Web deferred
    |
    +--> Phase 3: opt-in exported metrics reach trigger definitions -> new ruling -> cache/affected/
                 remote/WASM/offline mirrors/Bundle+CAS/SBOM/Starlark/Bazel eval
```

## 4. Phase 0: Foundation, Decisions, and Freeze Gate (split 0a / 0b)

**Phase 0a — basis and decisions (no placeholder freeze):**
- Apply R1 topology: create long-lived branch (working name `next`) from governance baseline; keep history/governance; remove old product tree on the new branch; add Rust workspace + dual license `LICENSE-APACHE`/`LICENSE-MIT`; old line maintenance-only; document v0.1.0 cutover/archive/manual migration policy.
- Add contributor bootstrap files and contract per D65: root `bootstrap.sh` (v1 Linux x64; `-h`/`--help` side-effect-free; `--mirror cn`, `--release`, `--install-compiler`, `--no-install-compiler`; A+ compiler probe/consent install; no system upgrade/rc/global Cargo-config writes; honors existing `CC`/virtual env), commit `rust-toolchain.toml` (exact stable pin + rustfmt/clippy/minimal, concrete version chosen here), committed `Cargo.lock`, workspace `rust-version` MSRV; pin `rustup-init` version + SHA-256; clean-container first-run/rerun smoke; old governance `bootstrap.sh` not carried as product bootstrap.
- Vendor official Bellard QuickJS `2026-06-04` snapshot with digest, license, patch series, static C build lane and fuzz/ASan/UBSan plan (D64 #6).
- Close the remaining field/contract spellings from D64: schema files and version table (D64 #11), diagnostics registry initial codes + `help`, CLI selector/flag grammar, plugin protocol error-code table/version format (D64 #12), link/copy rules and JS host API (D64 #7/#8), platform prerequisite schema spelling/parser, lock per-platform schema and local-state shape (D64 #1), limits defaults (60 s wall, 256 MiB heap, 1 MiB C stack, 16 MiB log/event buffer — exact schema spellings confirmed), release-guard command/flags (D64 #10), benchmark protocol.
- Prepare a v1-valid representative fixture/config/tutorial examples and schema drafts; clean documented contradictions (old architecture authority, diagnostics filenames, `why`/`explain`, `plan build`, `release_check`, tutorial `web`/v1-invalid adapters, `naming.md` historical markers).
- CI Linux x64 skeleton lanes (fmt/clippy/test/schema lint/golden/commit-shape/tree hygiene); benchmark harness skeleton/protocol; branch/cutover/migration policy recorded.

**Phase 0b — freeze gate (unblocks Phase 1 implementation):**
- Freeze JSON schemas (`polyorch.schema.json`, `polyorch-lock.schema.json`, `query.schema.json`, `events.schema.json`, `diagnostics.schema.json` + `diagnostics.json` registry, `provenance.schema.json`) only when schema lint/golden/unknown-tolerance tests pass, the example workspace validates, and four-face fake-plugin/contract fixture skeletons exist (D64 #11/#12/#13).
- Freeze CLI/diagnostic/protocol contract tables; afterwards changes follow the additive/schema-version rules, no silent breaking edits.

Acceptance 0a/0b:
- Workspace builds/tests on Linux x64 with `cargo test` including vendored QuickJS build (no external Python/Node/Lua runtime needed); `./bootstrap.sh -h` side-effect-free and `./bootstrap.sh` clean-container build path works per D65; `rust-toolchain.toml`/`Cargo.lock` committed; dual license files present; branch/cutover/maintenance policy recorded; no old CMake compatibility API in new crates.
- All D64-decided field/contract tables written in DESIGN; schemas pass validation/golden tests; example config validates; diagnostic registry lint/coverage skeleton passes; four-face fake fixtures skeleton exists.
- Governance gates pass after doc/code changes. No Phase-1 UI work starts before 0b freeze; Phase 0a/0b are explicit checkpoints.

## 5. Phase 1: Minimal Vertical Slice (v0.1.0, Linux x64 + Pixi; milestones 1a / 1b)

Goal: one real multi-language fixture runs end-to-end (query -> plan -> build/test -> lock/frozen -> artifacts/provenance -> downloaded release binary) and the adoption path is usable. Scope is not cut; it is delivered through two checkpoints.

**Phase 1a — core vertical slice:**
1. **Config and model**: strict closed schema per D64 #4 (targets/tasks/bindings single provider/platform sets/plugins table placeholder/schema version); parser + JSON Schema export; unknown keys/absolute paths/build-semantic fields/single adapter/explicit env/exec bindings; canonical platform table; typed needs with fixed verb list and artifact ref grammar (D64 #3); deterministic graph; task kinds native/copy/link/exec/group with copy/link output rules; adapter-controlled selectors.
2. **Built-in adapters** (D64 #5): CMake (presets/File API/compile_commands; out-of-tree enforced, source-tree binaryDir rejected; readonly vs explicit configure probe; native target selector; artifacts locator); Cargo (`cargo metadata` JSON, package/profile/feature selectors validated, `--locked/--offline` mapping, message-format JSON artifacts/diagnostics); process (manifest reuses task schema subset).
3. **Pixi EnvironmentProvider + system fallback** (D64 #5/#2): typed binding fields manifest/lockfile/environment; native manifests truth; read-only probe; locked materialize vs frozen verify-only; system explicit non-hermetic never silent; host PATH discovery recorded.
4. **Lock/locked/frozen engine** (D64 #1/#2): portable per-platform resolution lock (RFC 8785 JCS identity; host paths/digests local state/provenance; concrete QuickJS version; declared input digests; informational CLI/adapter versions excluded from identity); default/locked/frozen behavior; explicit manifest/hash coverage; `env install --locked` and frozen preflight; tests cross-host lock portability/patch-upgrade stability/system substitution rejection.
5. **Tasks, operations, embedded JS runtime** (D64 #6/#7/#8): copy/link with fd-relative confinement (`openat2`/dirfd fallback), reject special/multi-link files, symlink/glob/metadata rules, atomic replace file/symlink/empty dir only; single Rust operation registry exposed TOML/leaf CLI/JS host + generated `.d.ts`; embedded QuickJS 2026-06-04 static runner with limits/determinism/workspace-only module loader, `polyorch.fs` full minimal API, read-only task context, logs/error mapping; secrets precedence/streaming redaction; no shell/std/os/bytecode.
6. **CLI/machine contract** (D64 #11/#9): unified selectors (`target:`, `target:<id>#<verb>`, `task:`, `artifact:`, bare only if unique); commands graph/list/describe/plan/doctor/env show/artifacts/explain/schema/dependents/build/test/pack/run/clean/env install/init/fs copy/fs link; `--verbose`/log level; `--locked`/`--frozen` mutual exclusion; query single JSON always (including failures), execution NDJSON always ending `runFinished`; events/diagnostics/status enums fixed; 0–3 exit/status matrix (D64 #9); Phase 2 flags marked; leaf fs shared lock/schema.
7. **Provenance/artifacts/secrets/release guard** (D64 #10): core-computed canonical tree SHA-256, artifact records + provenance schema, private per-run dir `.polyorch/runs/<run-id>/`, core recomputes adapter/plugin metadata; streaming literal redaction with documented limits; release guard exact git porcelain-v2 check start/end, tracked config/lock/scripts, no dev overrides, lock match; dirty/unverified never release; provenance not signed.
8. **Scheduler/lifecycle/workspace state** (D64 #9): v1 sequential deterministic; task timeout/exclusive fields; cancel/timeout TERM-grace→KILL + process group/subreaper(+optional cgroup); workspace single-writer lock rejecting concurrent mutating runs exit 2; leaf fs mutating commands lock; read-only queries lock-free; run logs/event files private 0600/0700; bounded stdout event forwarding preserving lifecycle events; retention documented.
9. **Cache-key readiness**: freeze action descriptor/cache-key-version fields in task/provenance contract (no cache implementation; secrets excluded rules documented).
10. **Tests/fixtures** (all prior test layers): JSON schema/golden/unknown tolerance; lock host-portability/upgrade/system-rejection; probe purity; artifact handoff/provider contribution; config/task validation; operation parity/confinement/race/archive adversarial tests; JS runner limits/determinism/module confinement/host API; CLI/query/event/exit/diagnostic golden; provenance digest/redaction/release-guard matrices; scheduler timeout/cancel/workspace lock; fake adapter/provider seams.

**Phase 1b — release, hardening, and adoption (completes v0.1.0):**
- `polyorch init` v1-valid template; `polyorch doctor` defined checks/fix hints (Pixi/CMake/Cargo versions, lock, platform, plugins, cache/run dirs); `polyorch dependents <selector>` query schema tests; `--verbose`/log paths docs; make all tutorials/examples validate under v1 schema.
- Release pipeline: GitHub Releases Linux x64 archive + `.sha256` (integrity only), `.polyorch-version`, wrapper parsing `--locked/--frozen`/dev override before download, private cache permissions/secure extraction/re-verify checksum, MIT OR Apache-2.0 files + `THIRD_PARTY_NOTICES` (QuickJS MIT copyright/license).
- Unconditional old-glibc smoke using pinned container image digest/toolchain, measured glibc/libstdc++ baseline recorded in release metadata; no glibc bundling.
- Benchmark protocol executed for 100/1,000/10,000 synthetic targets (record hardware/OS/runner, cold/warm, >=5 repeats, median/min/max/memory peak, checksummed baseline artifact; numeric SLO/regression threshold set only after baseline in a separate ruling).
- Fresh-CI onboarding docs pinned to official setup-pixi action/version + CMake/Cargo prerequisites (explicit bootstrap; v1 managed store remains Phase 2 per D62/S5); contributor onboarding docs (D65 bootstrap flags/help/exit codes, package-manager matrix in clean containers, `--mirror cn` non-persistence/persistence snippet, optional zero-host-change Dev Container docs, no-Zig/Pixi/Nix default statement); migration guide/old-line maintenance window/cutover policy; docs single-source cleanup (D64 #13/D65).

Acceptance v0.1.0: all 1a/1b items above green; fixture demonstrates explicit bindings/typed refs/platforms, graph/plan/doctor/dependents single JSON, build/test CMake+Cargo, copy/link, embedded QuickJS JS task via host API with generated `.d.ts`, lock generated, `env install --locked`, `--frozen` pass/planted failures, NDJSON event order/exit codes, dry-run no execution/read-only probe, redaction/release guard, provenance digests, schema/diagnostic gates, wrapper/release smoke on Linux x64 without Rust/Python for core commands, unconditional old-glibc smoke, benchmark baseline recorded, `init`/`doctor`/docs valid, no external interpreter bundled, `--jobs` >1 rejected until Phase 2, governance gates green.

## 6. Phase 2: Multi-Language, Providers, Protocol, Platform Expansion (waves)

Trigger: Phase 1 acceptance passed and v0.1.0 released; scope additions require plan update and explicit ruling if reopened.

- **Phase 2a-1 — external protocol foundation:** finish normative JSON-RPC 2.0 stdio spec per D64 #12 (lifecycle `initialize`/`initialized`/`shutdown`/`exit`, version negotiation format/list, error-code table + `error.data` diagnostic mapping, four-face methods `adapter/*`, `env/*`, `dep/*`, `exec/*`, `$/event` notifications with requestId correlation, `$/cancelRequest` race/response rules, stdout/stderr discipline, no batch, no reverse requests, message-size/timeout/backpressure/crash/EOF); implement four-face fake external plugin contract fixtures and negative tests; close protocol open item only after they pass. `[plugins.<id>]` config/pinning/trust/clean-env/secret rules implemented and tested; plugin executable digest verified per D64 #1/#10/#12; core owns authoritative events/diagnostics/artifacts/exit.
- **Phase 2a-2 — core and trust capabilities:** vcpkg and Conan DependencyProviders (native manifests/locks truth, no transcription, provider contribution protocol D64 #3); Docker/Podman ExecutionProvider (digest lock, UID/mount/network/platform, host-side copy/link rule); narrow managed tool store (`polyorch tool install <name>@<version>` for `pixi`, optional `uv` only; pinned catalog URL+SHA-256, explicit only, mirror match, atomic locked cache, `list|verify|remove`, frozen verify-only); parallel scheduler (`--jobs N` default 1, persistent token pool + GNU Make FIFO jobserver server + bounded-adapter capability else exclusive, output/resource conflict serialization, `exclusive` adapters/tasks, fail-fast/`--keep-going` per D64 #9); GitHub Immutable Releases + Artifact Attestations (OIDC/Sigstore, wrapper optional verify/print), Docker buildx attestations+digest; first demand-backed channel (e.g., Homebrew own tap) with documented owner/credentials/rollback; conda EnvironmentProvider; optional Xrepo only on real demand; additive CI exporters from stable schemas (`--diagnostics-format sarif`, `--test-report junit`, documented mappings; NDJSON remains canonical).
- **Phase 2b — language breadth by real fixture order:** Python PEP 517/uv, Node/pnpm workspaces, dotnet/NuGet, Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild, Colcon/ROS 2; LuaRocks only real rockspec; each adapter needs real fixture + contract tests before mainline.
- **Phase 2c — platforms by CI evidence:** Linux arm64 -> macOS (x64/arm64 per available runner) -> Windows x64; each requires named CI runner ownership/cost and verification before claims; implements structured platform prerequisite schema/probe/ELF validation per D64 #2/#12 (dynamic glibc tuple, GLIBCXX/CXXABI symbol families, static/musl, kernel/distro predicates, e_machine/class, non-ELF policy); unsupported valid platform SKIP exit 3 vs prerequisite failure exit 2 vs unknown platform exit 2 (D64 #9); no loongarch64/riscv64 claims without CI evidence.
- **Cross-cutting clients (one owner wave):** MCP server adapter first after machine contract stable in 2a-2; TUI thin client after contract stability (2a-2/2b); IDE thin CLI/JSON adapter next (no DAP); Web deferred (future loopback read-only + token for writes); clients never own subprocesses/credentials; no LSP/debugger/full Docker UI; update PLAN/outline consistently.

Phase 2 acceptance: protocol four-face negative fixtures all pass; plugin config/lock/trust tests; each adapter/provider has real fixture + contract tests; parallel scheduler bounded/jobserver/output-conflict/timeout/cancel/signal/log isolation tests; managed store digest/mirror/cache/frozen tests; platform prerequisites diagnostics before execution; lock/frozen/provenance hold across providers; no second package lock; no silent fallback; no toolchain bundling/mode; exporters golden; MCP/TUI/IDE smoke tests as they land.

## 7. Phase 3: Ecosystem and Scale (Only on Measured Triggers + Ruling)

Each candidate requires evidence from opt-in exported events/provenance (no silent telemetry) meeting an explicit metric definition, then a new ruling:
- **Measurement basis:** Phase 1/2 already emit NDJSON events + provenance/artifacts in per-run dirs; document an export/metrics definition (e.g., repeated action-key hits/unchanged declared inputs, repeated wall-time share, PR plan graph size/unrelated target count, local parallel saturation, plugin/third-party counts, offline/compliance reports, duplicated macro case counts). No hidden collection; users/CI archive and compute with documented formulas. Thresholds and owners are set in the trigger ruling before implementation.
- **Task result cache:** measured >=2 runs re-executing same action key with unchanged declared inputs at meaningful share of CI/local wall time; cache-key-ready descriptor from Phase 1 (#10/#13) is the base; secrets excluded by defined rule; store/GC/trust design later.
- **Affected analysis:** large explicit graph + PR CI demonstrably running many unrelated targets (plan/graph/event statistics), not target count assumption; reverse-dependency query already exists since 1b.
- **Remote execution/remote cache:** local `--jobs` and cache stable/bounded, tasks hermetic (declared inputs/outputs/env/secrets) and single-machine parallelism saturated with evidence.
- **WASM light plugins:** external JSON-RPC protocol has real third-party adapters/providers and demonstrated isolation/distribution/performance pain; no second plugin mechanism before.
- **Bundle/CAS + future CacheBackend/BundleStore (D62/S2):** real cross-machine/offline environment-sharing or compliance demand; separate Bundle manifest/CAS/base-delta/dedup/GC/trust/attestation/platform-prerequisite/licensing design; optional OCI transport; never in `polyorch.lock`; no default toolchain bundling.
- **Offline mirrors/SBOM/provenance expansion:** real enterprise offline/compliance/mirror need; SBOM may start as provenance/release attachment.
- **Starlark/Pkl/CUE:** >=2 real repos duplicating the same non-expressible TOML macro and JS/terminal solutions insufficient; default stays TOML-only; embedded QuickJS covers task glue.
- **Bazel/Buck2 evaluation:** only when measured graph/scheduler bottleneck proves core limits; selective evaluation, never wholesale replacement.
- **Performance:** benchmark harness protocol fixed in Phase 0/1 (hardware/OS, cold/warm, repeats, median/min/max/memory peak, baseline artifact); 100/1k/10k baseline recorded in 1b; numeric SLO/regression thresholds and any daemon/cache/remote require baseline evidence + ruling.

## 8. Risks and Mitigations

| Risk | Mitigation |
|---|---|
| Scope creep into build system/package manager | Enforce boundary in schema/contracts; reject build config transcription; phase-gate additions |
| External protocol complexity / plugin soup | Keep four faces orthogonal; capability-gated minimal methods; canonical fixtures; no plugin-to-plugin calls |
| Distribution/supply-chain gaps (bus factor 1, no tags today) | Release from clean tags; SHA-256 + version pin/wrapper in Phase 1; signing/channels Phase 2; documented release checklist |
| Script fragmentation / arbitrary code risk | Single embedded QuickJS JS stack (no duplicate script tech/SDK), workspace-confined host fs/no shell host binding, same-binary isolated runner + resource limits, explicit task graph, plan/dry-run, no implicit hooks, no inline shell in TOML, inputs/outputs, provenance, opt-in secrets |
| Embedded engine supply-chain/update risk | Pin vendored QuickJS version; C compiler only at build time; static link/self-contained release; license/SBOM/security update checks; serialization limits/fuzz tests; keep Starlark backlog only |
| Linux binary compatibility mismatch | Record measured glibc/libstdc++ baseline in release/artifact metadata; PEP 600 tuple/GLIBCXX symbol-version checks, static/musl rules, optional kernel/distro constraints, old-glibc baseline smoke; stable pre-execution/import diagnostics; no glibc bundling |
| Missing/stale provider executable (`pixi`, `uv`, `docker`) | Probe + explicit error with fix hint; record version/source; no implicit downloads; `--locked` may provision locked env, `--frozen` requires preinstalled locked/verified state (host not claimed OS-hermetic) |
| Hidden environment drift (system fallback, PATH) | Explicit provider selection; system/non-hermetic allowed only normal/`--locked` when explicitly selected, rejected in `--frozen`; injection-contract PATH (D51 lesson) |
| Frozen vs fresh CI confusion | Two-mode contract (`--locked` lock-immutable + locked provisioning; `--frozen` locked+no PolyOrch network/download/install/environment/lock writes+locked/verified providers; host not claimed OS-hermetic); tests for planted drift and non-hermetic lock |
| Task secret/path leakage | Confined copy rules, `pass_env`/`secrets` allowlists, fixed env precedence, redaction tests, release guard script digests and dirty-source block |
| Checksum overclaim / wrapper supply chain | Docs state SHA-256 integrity only; Phase 2 attestations/signing; wrapper cache lock/atomic checksum/offline behavior and dev-override rejection tested |
| Parallel oversubscription | v1 sequential core execution with native tool parallelism; Phase 2 opt-in `--jobs` with conflict tests |
| Historical docs drift/unsupported claims | Fix O2/O4/O5 status and keep next-gen docs authoritative for new line; governance gates |
| Single host/OS baseline | v1 Linux x64 only; expand only with verified CI runners; platform capability explicit |

## 9. Open Items (Not Yet Ruled / Deferred)

- Working branch name finalization (`next` placeholder), concrete governance/CI workflow separation on old vs new branch; old-line maintenance window end date and user migration guide final content (policy R1 resolved; execute in 1b/0a).
- Phase 0a concrete field/key spellings and numeric tables: protocol application error-code numbers, `protocolVersion` matching table, exact platform prerequisite version parser/`distro_constraint` grammar/ELF scanner library choice, initial diagnostic code registry list, exact JSON Schema draft/tooling choices; benchmark baseline hardware/baseline numbers (protocol fixed; numbers measured in 1b; thresholds later ruling).
- Release credentials/secrets for first `v0.1.0` GitHub release; exact `actions/attest` workflow and wrapper verification UX (Phase 2a-2 policy); GitHub Immutable Release availability check; cosign/minisign trigger.
- Managed tool store exact catalog entries/update automation/cache path per OS (Phase 2a-2 policy R2 resolved; implementation there).
- QuickJS exact snapshot digest/patch series maintenance process (version 2026-06-04 chosen D64 #6; security response/update owner ownership documented in 0a/1a); upstream advisory watch procedure.
- Cross-platform CI runner ownership/cost for 2c; old-glibc baseline container digest/measured baseline (1b).
- D65 bootstrap implementation details: exact pinned `rustup-init` version + SHA-256 and update/owner procedure; exact per-distro package-manager command/package set and clean-container validation matrix; mirror preset endpoint maintenance (TUNA/RsProxy checked 2026-12-21); optional Dev Container docs/acceptance; future zero-sudo private Zig compiler only on explicit demand + new ruling.
- Phase 3 items remain evidence-gated with defined measurement formulas but thresholds/implementation require new ruling (cache/affected/remote/WASM/offline mirrors/Bundle+CAS/SBOM/Starlark/Bazel evaluation).
- Historical current-line open items (T-H7 legacy knob removal, python face beta, Rust deferred register, O2/O5 whitepaper claim cleanup) remain on old line; O4 closed in history archive.
- Resolved by D64 (closed): lock portability/multi-platform/QuickJS placeholder; frozen/hermetic/probe purity; artifact handoff/provider composition; config schema closure/matrix/metadata/native/process fields; v1 adapter/provider contracts + capability fields; QuickJS source/version/security/notices; JS host API/module/determinism/limits; fs/archive security; scheduler/jobserver/determinism/output conflicts/timeouts/cancel/exit matrix/workspace lock/backpressure; provenance/artifact digest/redaction/release guard; CLI/schema/diagnostics/version table; plugin config/trust/JSON-RPC protocol; phase split/init/doctor/dependents/cache-key readiness/measurement/governance.
- Resolved by D65 (closed): contributor/end-user bootstrap split; single root `bootstrap.sh` for v1 Linux x64; `-h`/flags/exit codes; A+ system compiler detection/prompt/install/noninteractive flag/no-mutation flag; existing virtual env reuse; no default Zig/Pixi/Nix; optional Dev Container; pinned rustup-init/toolchain/Cargo.lock/MSRV; opt-in invocation-scoped China mirror; bootstrap separate from runtime `--frozen`.

## 10. Definition of Done (Phase 1 / v0.1.0)

- [ ] Phase 0a/0b gates passed: branch topology/cutover/migration policy, dual license, workspace skeleton + vendored QuickJS 2026-06-04 build lane/security plan, frozen schemas/diagnostic registry with lint/golden/example validation/four-face fixture skeleton, benchmark protocol, docs contradiction cleanup.
- [ ] `cargo fmt --check`, `cargo clippy`, `cargo test` green on Linux x64; cgroup/openat2 fallback tests where applicable; ASan/UBSan/fuzz lane for QuickJS.
- [ ] Contributor bootstrap: root `bootstrap.sh -h`/`--help` side-effect-free exit 0, unknown arg exit 2; clean Linux x64 container first-run builds via A+ system compiler (interactive/`--install-compiler`), non-interactive default/`--no-install-compiler` never mutate system; existing `CC`/virtual env skips install; broken compiler compile+link probe fails distinctly; no system upgrade/rc/global Cargo-config writes; pinned rustup-init SHA-256 verified; `rust-toolchain.toml`/`Cargo.lock`/MSRV in place; `--mirror cn` invocation-scoped without user/repo config writes; `--release` builds; rerun idempotent; old-line governance bootstrap absent on `next`.
- [ ] JSON Schema files (config/lock/query/events/diagnostics + registry/provenance) and golden snapshots committed; four-version contract table verified; unknown-field/enum tolerance and config strict-unknown tests; `polyorch schema --json` exports all.
- [ ] Fixture builds/tests through CMake/Cargo, built-in copy/link, embedded QuickJS JS task via `polyorch.fs` + `.d.ts`, Pixi env with typed bindings, canonical platforms, typed needs + artifact handoff/provider contribution; operation registry parity across TOML/leaf CLI/JS host; runner limits/determinism/module confinement/cancellation; no shell/std/os/bytecode/external interpreter.
- [ ] Lock (portable per-platform, JCS, concrete QuickJS, no output digests, informational versions excluded), `env install --locked`, `--locked`/`--frozen` negative tests (drift, non-hermetic, missing tool/env, system substitution, dev override); host A lock validates on host B different path; patch version no churn; QuickJS mismatch rejected.
- [ ] CLI/machine contract: selectors/operands/flags; query single-JSON even on failure; execution NDJSON always ending `runFinished` (including pre-run validation failure); events payload/status enums; diagnostics object+registry+help; exit/status matrix (0-3, cancel/timeout, partial skip, platform boundaries, keep-going); dry-run readonly probe with no configure/mutation; leaf fs args/JSON/lock/exit.
- [ ] Task/fs/script security: copy/link fd-relative confinement/race/symlink/hardlink/special/multi-link/atomic-dir failures; glob/metadata rules; malicious archive adversarial extraction tests for tool store/wrapper; JS host writes only declared outputs; secrets precedence/pass_env missing/streaming chunk-boundary redaction + documented encoded/binary/artifact limits; release guard git porcelain-v2 dirty/untracked/submodule/ignored/dev-override/start-end/output-exclusion matrix; core recomputes adapter-provided digests; provenance schema/canonical tree golden.
- [ ] Scheduler/lifecycle: v1 sequential; timeout/cancel TERM→KILL, process group+subreaper (+optional cgroup) orphan cleanup; workspace single-writer lock/leaf fs lock/read-only queries; per-run private dirs/log perms/retention; bounded stdout backpressure preserving lifecycle events; `--jobs`>1 rejected until Phase 2; Phase 2 jobserver/bounded adapter tests planned in contract fixtures.
- [ ] Adapter/provider contracts: CMake out-of-tree/native selector/File API lifecycle/readonly vs configure; Cargo package/profile/features/offline flags/JSON messages; process manifest schema reuse; Pixi manifest/lockfile/environment binding + mode mapping; contribution protocol conflict diagnostics; capability card tests.
- [ ] `init` (v1-only template), `doctor` checks/fix hints, `dependents` query, `--verbose`/log paths, cache-key descriptor fields, fresh-CI setup-pixi/docs prerequisites, contributor bootstrap/CONTRIBUTING/mirror/Dev Container docs; no v1-invalid examples in docs/tutorials.
- [ ] Release archive + `.sha256` + exact `.polyorch-version` + wrapper pre-CLI mode/dev-override handling, private cache/secure extraction/re-verify checksum/offline; MIT OR Apache-2.0 + `THIRD_PARTY_NOTICES` (QuickJS MIT); integrity-only wording; release metadata measured Linux compatibility baseline; unconditional old-glibc pinned-image smoke passes.
- [ ] Benchmark protocol run for 100/1k/10k targets with hardware/runner/cold-warm/repeats/statistics/baseline artifact; no invented numeric SLO before baseline.
- [ ] Docs single-source cleanup + CONTRIBUTING/SECURITY/DCO-license transition/credential backup; governance gates (`bash scripts/check.sh --strict`) green; old CMake compatibility absent.
## 11. Evidence Notes (C2)

External facts referenced by this plan (CI tools, lock semantics, protocol precedents,
checksum/attestation limits, task practices, embedded QuickJS/script-engine precedents,
cache/Bundle/client patterns, Linux binary compatibility and structured prerequisites,
dependency authority, toolchain/lockfile patterns, managed-tool/release-channel patterns,
diagnostics/schema evolution, parallel/output practices) are cited with primary-source
URLs and the 2026-12-18 / 2026-12-21 check dates in [DESIGN.md](./DESIGN.md) §11 and the
whitepaper adjudication record (including vcpkg/uv/cc-rs/rustup/mirror/virtual-env sources
for D65). Unimplemented ecosystem-specific adapter behavior remains TBD until each phase
verifies primary sources (C2).
