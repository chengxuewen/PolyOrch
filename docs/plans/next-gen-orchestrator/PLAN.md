# PolyOrch Next-Generation Implementation Plan

| Field | Value |
|---|---|
| Status | Tracked implementation plan for the replacement line (phases 0a-2b passed locally; Phase 2c local scope/IDE, D78/D80, T3-0 basis (formula v2), T3 trigger assessment and T3-9 threshold ruling landed; G2c/G3 pending; no public release/remote CI claim) |
| Date | 2026-12-18 (D65 revision 2026-12-21; long-range plan merged 2026-12-21; D78/D80 TUI landed 2026-12-23) |
| Decision basis | D56-D66: D56 (ten adjudications), D57 (ecosystem integration model), D58 (script/runtime policy; script-runtime parts superseded by D62/S1), D59 and D63 (documentation baseline revisions), D60 (expert-panel review adjudications), D61 (remaining open-item adjudications), D62 (second-round adjudications), D64 (third-round expert-panel adjudications), D65 (contributor bootstrap/onboarding), D66 (AgentsKit governance baseline), LR1-LR9 (§2.6 long-range plan adjudications, 2026-12-21) |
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
macOS/Windows/other architectures; Web/VS Code UI (D78 added the executable thin TUI line/streaming frontend; D80 landed the full-screen interactive targets TUI with `--plain` fallback; T2C-4 adds thin IDE CLI/JSON); task result caching, affected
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
| R1 | Branch/repository topology | A | Same repo long-lived branch `next` (LR1); keep history/governance assets, remove old product tree on new branch; old line maintenance-only for 90 days after v0.1.0 then tag/archive/freeze (LR2); v0.1.0 switches default branch and ships manual migration guide; no compat layer |
| R2 | Managed tool store | A (host-in-lock part superseded by D64 #1) | Narrow catalog: `pixi`, optional `uv` only; built-in pinned catalog (version/platform -> official URL + SHA-256) shipped with PolyOrch; explicit `tool install <name>@<version>` only, mirror must match digest; cache atomic/locked, `tool list/verify/remove`; lock records portable logical identity/catalog digest for managed tools while host paths/executable digests go to local state/provenance (D64 #1); `--frozen` verifies/never installs; no implicit tool download |
| R3 | Release trust & channels | A | GitHub Artifact Attestations (OIDC/Sigstore, SLSA Build L2, offline verify) + Immutable Releases primary; wrapper optional verify/print command; cosign/minisign only on non-GitHub/offline need; channels: v1 Releases → 2a attestations + optional Docker digest image → 2b one channel at a time on demand (Homebrew own tap, Scoop/winget, Pixi/conda-forge, apt, cargo/npm/PyPI wrappers) with documented owner/credentials/rollback |
| R4 | Phase 2 parallel scheduler | A (superseded by D64 #9) | `--jobs N` (default 1) bounded deterministic; topo+lexicographic queue, global seq; declared-output overlap/nesting serialized + diagnostics, task `exclusive = true`; fail-fast cancels siblings/process trees, `--keep-going` independent continuation/dependent skip; per-task log isolation, `[taskId]`/`--output=group`, bounded queues; persistent token pool + GNU Make FIFO jobserver + bounded-adapter capability (not the earlier snapshot `floor(N/active)` hint; D64 #9); event/exit schema unchanged |
| R5 | Diagnostics & schema evolution | A | Immutable string codes `POLYORCH_<AREA>_<SLUG>` fixed areas; registry `schemas/diagnostics.json` + generated docs + CI gate; message mutable/code stable; four independent integer schema versions (toml `schema`, lock `schemaVersion`, query/event/diagnostic `schemaVersion`); same major additive-only (consumers ignore unknown), breaking requires major/version bump + migration/dual-emit; explicit `polyorch migrate`, no auto-edit |
| R6 | Phase 2 priority & Phase 3 triggers | A | Phase 2: 2a protocol/vcpkg/Conan/Docker/Podman/tool store/`--jobs`/attestations (demand-backed channels are 2b per R3/LR7); 2b adapters by real fixture order Python→Node→dotnet→Gradle→Flutter→SwiftPM→Colcon (LuaRocks only real rockspec, xrepo only real demand); 2c platforms Linux arm64→macOS→Windows only with CI runner verification; Phase 3 each item requires measured trigger + ruling (cache/affected/remote/WASM/offline mirrors/SBOM/Starlark/Bazel eval); benchmark 100/1000/10000 targets before setting performance targets |

### 2.3 Second-round adjudications (D62, user-adjudicated one by one)

| # | Decision | Ruling | Consequence |
|---|---|---|---|
| S1 | Script stack and atomic operations | A (revised to embedded QuickJS) | Single JS script stack: pinned vendored QuickJS statically linked in PolyOrch, same-binary isolated runner/limits, JS/ES modules (`runtime = "js"`); no external Python/Node/Lua orchestration runtime, no Boa; built-in `copy` + new filesystem `link` ops with one Rust registry exposed as TOML tasks, leaf CLI (`polyorch fs copy` / `polyorch fs link`), and generated JS host bindings (`polyorch.fs.*` + `.d.ts`); no duplicate maintained script libraries; host API workspace-confined fs/task context only, no arbitrary shell/child-process binding; packaging/compiler link delegated to native tools/adapter tasks; script engine version/script digest/env/input/output in provenance; `--frozen` needs no interpreter download |
| S2 | Bundle/CAS/cache scope | A | v1 has no task cache, CAS, Bundle export/import, CacheBackend/BundleStore; Bundle+CAS are Phase 3 candidates with measured triggers + new ruling; lock still never stores output content digests; future Bundle needs separate schema/trust/attestation/platform-prerequisite/licensing/GC design; no bypass of R3/R2 boundaries |
| S3 | TUI/Web/IDE/MCP clients | A | v1 CLI + single-JSON queries + NDJSON events/diagnostics/exit codes only; TUI is Phase 2 thin client after contract stability (no views for nonexistent features), MCP before dedicated IDE plugin, IDE thin CLI/JSON adapter (no DAP), Web deferred; future serve loopback/read-only with token/auth for writes; MCP/IDE never own subprocesses/credentials, while D78 EX2 permits the TUI thin frontend to launch the current CLI executable through the existing engine without duplicate engine/credentials; no LSP/debugger/full Docker UI |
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

### 2.6 Long-range plan adjudications (LR1-LR9, user-adjudicated one by one, 2026-12-21)

| # | Decision | Ruling | Consequence |
|---|---|---|---|
| LR1 | Replacement branch name | A | Keep `next` as the long-lived replacement branch; cut over to the default branch at v0.1.0 per D61/R1 |
| LR2 | Old-line maintenance window | A | Old CMake line stays maintenance-only (security/blocking fixes) for 90 days after v0.1.0 release, then tag/archive/freeze; manual migration guide, no compatibility layer |
| LR3 | AgentsKit license/submodule policy | A | Keep AgentsKit as submodule tool; license confirmed MIT by same author 2026-12-22 (D71): public distribution/archiving allowed, pack/template copies need a separate ruling; push local upstream fixes when authorized and keep pin fetchable or record an explicit user-approved carry policy |
| LR4 | Phase 0a technical contract details | A | T0A-5 proposes all field/table/draft-schema/tooling defaults into DESIGN/draft fixtures and passes validators/review; architecture/external/license/cost decisions still return to the user one by one |
| LR5 | Release governance | A | DCO sign-off (no CLA adopted; enforced on new commits from a recorded cutoff without rewriting history), license transition note, and solo-maintainer release credential policy note (second-custodian/recovery-drill waived by user ruling 2026-12-22, D71) |
| LR6 | CI runner/images ownership | A | GitHub-hosted runners with pinned image/toolchain digests on Linux and pinned runner label/OS image version plus toolchain versions on macOS/Windows; each new platform records owner/cost before implementation; dedicated/self-hosted runners only on measured need plus new ruling |
| LR7 | Demand-backed channels/Xrepo | A | No channel or Xrepo adapter without a recorded real-demand record (requester/use case, target link or rockspec, owner, rollback; release channels also record credential owner/custodian and secret-store reference, never secret values); one channel at a time; no demand requires an explicit user deferral ruling; no speculative implementation |
| LR8 | Bootstrap pin/update policy | A | Pin exact `rustup-init` version and SHA-256 in-repo with named update owner/procedure; verify per-distro package-manager matrix in clean containers; revalidate mirror endpoints on updates; Dev Container docs optional; no private Zig compiler without demand plus ruling |
| LR9 | QuickJS maintenance/CVE/fuzz | A | Named owner watches advisories; pinned snapshot/patch series; bounded nightly fuzz + ASan/UBSan with corpus/crash triage/retention; CVE path re-vendors exact fix, reruns regression/sanitizers, updates lock/provenance/notices and release note; never auto-follow latest upstream |

### 2.7 Examples, self-hosting, and executable TUI adjudications (D78, user-adjudicated one by one, 2026-12-22)

| # | Decision | Ruling | Consequence |
|---|---|---|---|
| EX1 | Self-hosting / dogfooding | A | Dual-track: repo-root dogfood `polyorch.toml` plus a standalone public multi-language example workspace with examples, tutorial chapters, and tests; staged delivery |
| EX2 | TUI execution boundary | B | `polyorch tui` becomes an executable thin frontend reusing the existing CLI execution engine/scheduler; no duplicate engine or credentials; non-TTY/CI disables execution and falls back safely; supersedes the read-only-TUI-only boundary for this workstream; docs/contracts/tests/tutorials update with implementation |
| EX3 | Example/tutorial language scope | A | Core five stacks first: C/C++ (CMake), Rust (Cargo), C# (dotnet), Python (uv), JS/TS (pnpm); Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild, and Colcon/ROS 2 public examples/tutorials are deferred to a later phase (existing adapters/fixtures remain) |

Implementation landed on branch `next` under D78: `docs/plans/d78-examples-selfhost/PLAN.md`
and `docs/plans/d78-executable-tui/PLAN.md` executed their tracked tasks (root
`polyorch.toml`, `examples/tutorial/` five-stack workspace, tutorial/contract tests,
line-oriented target counts/tree/details, execution parser/gate/streaming runner,
PTY/signal/secret tests, and docs/status updates). Addendum (2026-12-22): TUI target view
ruling A initially chose a line-oriented target count/tree/detail snapshot first. D80
(2026-12-23) supersedes the deferral for user-visible interaction: full-screen interactive
TUI (ratatui 0.29/crossterm 0.28, panes/keyboard/help/cancel/restore, `--plain`/disabled
line fallback) was implemented locally under
[`../d80-fullscreen-tui/PLAN.md`](../d80-fullscreen-tui/PLAN.md) with A1-A13 automated
acceptance evidence at [`../../governance/d80-tui-evidence.md`](../../governance/d80-tui-evidence.md).
Local verification is recorded in `.agents/memorys/status.md`; G2c/G3 remain pending and
public v0.1.0 release/remote CI are not claimed.

## 3. Delivery Dependency Graph

```text
Phase 0a: branch/license/workspace/QuickJS vendor + bootstrap.sh/rust-toolchain/Cargo.lock
          + open-field decisions + docs cleanup
    |
    v
Phase 0b: core schema/diagnostic/CLI freeze gate + protocol fixture/config skeleton
    |
    v
Phase 1a: core model/graph/adapters/Pixi/lock/tasks+JS/provenance/CLI/lifecycle + tests
    |
    v
Phase 1b: adoption/release hardening + release/wrapper/notices + old-glibc smoke
          + benchmark baseline + onboarding docs + migration guide + docs cleanup
    |
    v
v0.1.0 release (G1b)
    |
    +--> Phase 2a-1: final external protocol spec/freeze + four-face fake fixtures/negative tests
    |        |
    |        v
    |   Phase 2a-2: vcpkg/Conan + Docker/Podman + narrow managed store + parallel jobserver
    |              + attestations + SARIF/JUnit exporters + conda + MCP + migrate
    |        |
    |        +--> Phase 2b: language adapters by real fixture order; TUI thin; Xrepo on demand; demand-backed channels
    |        +--> Phase 2c: Linux arm64 -> macOS -> Windows (CI-owned runners) + prerequisites; IDE thin
    |        +--> Web deferred (future loopback/read-only + token for writes)
    |
    +--> Phase 3: opt-in exported metrics reach trigger definitions -> new ruling -> cache/affected/
                 remote/WASM/offline mirrors/Bundle+CAS/SBOM/Starlark/Bazel eval/perf thresholds
```

## 4. Phase 0: Foundation, Decisions, and Freeze Gate (split 0a / 0b)

**Phase 0a — basis and decisions (no placeholder freeze):**
- Apply R1 topology: create long-lived branch `next` (LR1) from governance baseline; keep history/governance; remove old product tree on the new branch; add Rust workspace + dual license `LICENSE-APACHE`/`LICENSE-MIT`; old line maintenance-only for 90 days after v0.1.0 then archive/freeze (LR2); document cutover/manual migration policy.
- Add contributor bootstrap files and contract per D65: root `bootstrap.sh` (v1 Linux x64; `-h`/`--help` side-effect-free; `--mirror cn`, `--release`, `--install-compiler`, `--no-install-compiler`; A+ compiler probe/consent install; no system upgrade/rc/global Cargo-config writes; honors existing `CC`/virtual env), commit `rust-toolchain.toml` (exact stable pin + rustfmt/clippy/minimal, concrete version chosen here), committed `Cargo.lock`, workspace `rust-version` MSRV; pin `rustup-init` version + SHA-256; clean-container first-run/rerun smoke; old governance `bootstrap.sh` not carried as product bootstrap.
- Vendor official Bellard QuickJS `2026-06-04` snapshot with digest, license, patch series, static C build lane and fuzz/ASan/UBSan plan (D64 #6).
- Close the remaining field/contract spellings from D64: schema files and version table (D64 #11), diagnostics registry initial codes + `help`, CLI selector/flag grammar, plugin protocol error-code table/version format (D64 #12), link/copy rules and JS host API (D64 #7/#8), platform prerequisite schema spelling/parser, lock per-platform schema and local-state shape (D64 #1), limits defaults (60 s wall, 256 MiB heap, 1 MiB C stack, 16 MiB log/event buffer — exact schema spellings confirmed), release-guard command/flags (D64 #10), benchmark protocol.
- Prepare a v1-valid representative fixture/config/tutorial examples and schema drafts; clean documented contradictions (old architecture authority, diagnostics filenames, `why`/`explain`, `plan build`, `release_check`, tutorial `web`/v1-invalid adapters, `naming.md` historical markers).
- CI Linux x64 skeleton lanes (fmt/clippy/test/schema lint/golden/commit-shape/tree hygiene); benchmark harness scaffold plus protocol decision inputs (protocol document/schema finalized in 0b T0B-4); branch/cutover/migration policy recorded.

**Phase 0b — freeze gate (unblocks Phase 1 implementation):**
- Freeze JSON schemas (`polyorch.schema.json`, `polyorch-lock.schema.json`, `query.schema.json`, `events.schema.json`, `diagnostics.schema.json` + `diagnostics.json` registry, `provenance.schema.json`) only when schema lint/golden/unknown-tolerance tests pass, the example workspace validates, and four-face fake-plugin/contract fixture skeletons exist (D64 #11/#12/#13).
- Freeze CLI/diagnostic/schema contract tables and the four-face protocol fixture/config skeleton; the final external protocol normative contract freezes at G2a1 only after the complete four-face negative fixture suite passes (D64 #13). Afterwards frozen contract changes follow the additive/schema-version rules, no silent breaking edits.

Acceptance 0a/0b:
- Workspace builds/tests on Linux x64 with `cargo test` including vendored QuickJS build (no external Python/Node/Lua runtime needed); `./bootstrap.sh -h` side-effect-free and `./bootstrap.sh` clean-container build path works per D65; `rust-toolchain.toml`/`Cargo.lock` committed; dual license files present; branch/cutover/maintenance policy recorded; no old CMake compatibility API in new crates.
- All D64-decided field/contract tables written in DESIGN; schemas pass validation/golden tests; example config validates; diagnostic registry lint/coverage skeleton passes; four-face fake fixtures skeleton exists.
- Governance gates pass after doc/code changes, including the D66 AgentsKit submodule/generated-layer carrier and its license/pin conditions tracked in G0a. No Phase-1 implementation starts before 0b freeze; Phase 0a/0b are explicit checkpoints.

## 5. Phase 1: Minimal Vertical Slice (v0.1.0, Linux x64 + Pixi; milestones 1a / 1b)

Goal: one real multi-language fixture runs end-to-end (query -> plan -> build/test -> lock/frozen -> artifacts/provenance -> downloaded release binary) and the adoption path is usable. Scope is not cut; it is delivered through two checkpoints.

**Phase 1a — core vertical slice:**
1. **Config and model**: strict closed schema per D64 #4 (targets/tasks/bindings single provider/platform sets/plugins table placeholder/schema version); parser + JSON Schema export; unknown keys/absolute paths/build-semantic fields/single adapter/explicit env/exec bindings; canonical platform table; typed needs with fixed verb list and artifact ref grammar (D64 #3); deterministic graph; task kinds native/copy/link/exec/group with copy/link output rules; adapter-controlled selectors.
2. **Built-in adapters** (D64 #5): CMake (presets/File API/compile_commands; out-of-tree enforced, source-tree binaryDir rejected; readonly vs explicit configure probe; native target selector; artifacts locator); Cargo (`cargo metadata` JSON, package/profile/feature selectors validated, `--locked/--offline` mapping, message-format JSON artifacts/diagnostics); process (manifest reuses task schema subset).
3. **Pixi EnvironmentProvider + explicit system provider** (D64 #5/#2): typed binding fields manifest/lockfile/environment; native manifests truth; read-only probe; locked materialize vs frozen verify-only; system explicit non-hermetic never silent; host PATH discovery recorded. No provider "fallback list" or implicit system substitution.
4. **Lock/locked/frozen engine** (D64 #1/#2): portable per-platform resolution lock (RFC 8785 JCS identity; host paths/digests local state/provenance; concrete QuickJS version; declared input digests; informational CLI/adapter versions excluded from identity); default/locked/frozen behavior; explicit manifest/hash coverage; `env install --locked` and frozen preflight; tests cross-host lock portability/patch-upgrade stability/system substitution rejection.
5. **Tasks, operations, embedded JS runtime** (D64 #6/#7/#8): copy/link with fd-relative confinement (`openat2`/dirfd fallback), reject special/multi-link files, symlink/glob/metadata rules, atomic replace file/symlink/empty dir only; single Rust operation registry exposed TOML/leaf CLI/JS host + generated `.d.ts`; embedded QuickJS 2026-06-04 static runner with limits/determinism/workspace-only module loader, `polyorch.fs` full minimal API, read-only task context, logs/error mapping; secrets precedence/streaming redaction; no shell/std/os/bytecode.
6. **CLI/machine contract** (D64 #11/#9): unified selectors (`target:`, `target:<id>#<verb>`, `task:`, `artifact:`, bare only if unique); commands graph/list/describe/plan/doctor/env show/artifacts/explain/schema/dependents/build/test/pack/run/clean/env install/init/fs copy/fs link; `--verbose`/log level; `--locked`/`--frozen` mutual exclusion; query single JSON always (including failures), execution NDJSON always ending `runFinished`; events/diagnostics/status enums fixed; 0–3 exit/status matrix (D64 #9); Phase 2 flags marked; leaf fs shared lock/schema.
7. **Provenance/artifacts/secrets/release guard** (D64 #10): core-computed canonical tree SHA-256, artifact records + provenance schema, private per-run dir `.polyorch/runs/<run-id>/`, core recomputes adapter/plugin metadata; streaming literal redaction with documented limits; release guard exact git porcelain-v2 check start/end, tracked config/lock/scripts, no dev overrides, lock match; dirty/unverified never release; provenance not signed.
8. **Scheduler/lifecycle/workspace state** (D64 #9): v1 sequential deterministic; task timeout/exclusive fields; cancel/timeout TERM-grace→KILL + process group/subreaper(+optional cgroup); workspace single-writer lock rejecting concurrent mutating runs exit 2; leaf fs mutating commands lock; read-only queries lock-free; run logs/event files private 0600/0700; bounded stdout event forwarding preserving lifecycle events; retention documented.
9. **Cache-key readiness**: freeze action descriptor/cache-key-version fields in task/provenance contract (no cache implementation; secrets excluded rules documented).
10. **Tests/fixtures** (all prior test layers): JSON schema/golden/unknown tolerance; lock host-portability/upgrade/system-rejection; probe purity; artifact handoff/provider contribution; config/task validation; operation parity/confinement/race/archive adversarial tests; JS runner limits/determinism/module confinement/host API; CLI/query/event/exit/diagnostic golden; provenance digest/redaction/release-guard matrices; scheduler timeout/cancel/workspace lock; fake adapter/provider seams.

**Phase 1b — release, hardening, and adoption (completes v0.1.0):**
- `polyorch init` v1-valid template; `polyorch doctor` defined checks/fix hints (Pixi/CMake/Cargo versions, lock, platform, plugins, cache/run dirs); `polyorch dependents <selector>` query schema tests; `--verbose`/log paths docs; make all tutorials/examples validate under v1 schema.
- Release pipeline: GitHub Releases Linux x64 archive built in the pinned Linux x64 compatibility build image + `.sha256` (integrity only), `.polyorch-version`, wrapper parsing `--locked/--frozen`/dev override before download, private cache permissions/secure extraction/re-verify checksum, MIT OR Apache-2.0 files + `THIRD_PARTY_NOTICES` (QuickJS MIT copyright/license + dependency license manifest), dependency audit/license gate, CLI/action least-privilege release workflow hardening.
- Unconditional old-glibc smoke using pinned container image digest/toolchain, measured glibc/libstdc++ baseline recorded in release metadata; no glibc bundling; structured pre-execution platform-prerequisite/ELF diagnostics are implemented in Phase 2c per D62/S4, not silently promised in 1b.
- Benchmark protocol executed for 100/1,000/10,000 synthetic targets (record hardware/OS/runner, cold/warm, >=5 repeats, median/min/max/memory peak, checksummed baseline artifact; numeric SLO/regression threshold set only after baseline in a separate ruling).
- Fresh-CI onboarding docs pinned to official setup-pixi action/version + CMake/Cargo prerequisites (explicit bootstrap; v1 managed store remains Phase 2 per D62/S5); contributor onboarding docs (D65 bootstrap flags/help/exit codes, full package-manager matrix in clean containers, `--mirror cn` non-persistence/persistence snippet, optional zero-host-change Dev Container docs, no-Zig/Pixi/Nix default statement); governance docs (DCO sign-off rules/CI check per LR5 with no CLA adopted, license transition note, solo-maintainer release credential policy note per D71); migration guide/old-line maintenance window/cutover policy; docs single-source cleanup (D64 #13/D65).

Acceptance v0.1.0: all 1a/1b items above green; fixture demonstrates explicit bindings/typed refs/platforms, graph/plan/doctor/dependents single JSON, build/test CMake+Cargo, copy/link, embedded QuickJS JS task via host API with generated `.d.ts`, lock generated, `env install --locked`, `--frozen` pass/planted failures, NDJSON event order/exit codes, dry-run no execution/read-only probe, redaction/release guard, provenance digests, schema/diagnostic gates, wrapper/release smoke on Linux x64 without Rust/C compiler/Python/Node/Lua for core commands in a minimal smoke image, notices/license manifest present, unconditional old-glibc smoke, benchmark baseline recorded, `init`/`doctor`/docs valid, no external interpreter bundled, `--jobs` >1 rejected until Phase 2, governance gates green including D66 license/submodule conditions.

## 6. Phase 2: Multi-Language, Providers, Protocol, Platform Expansion (waves)

Trigger: Phase 1 acceptance passed and v0.1.0 released; scope additions require plan update and explicit ruling if reopened.

- **Phase 2a-1 — external protocol foundation:** finish normative JSON-RPC 2.0 stdio spec per D64 #12 (lifecycle `initialize`/`initialized`/`shutdown`/`exit`, version negotiation format/list, error-code table + `error.data` diagnostic mapping, four-face methods `adapter/*`, `env/*`, `dep/*`, `exec/*`, `$/event` notifications with requestId correlation, `$/cancelRequest` race/response rules, stdout/stderr discipline, no batch, no reverse requests, message-size/timeout/backpressure/crash/EOF); implement four-face fake external plugin contract fixtures and negative tests; close protocol open item only after they pass. `[plugins.<id>]` config/pinning/trust/clean-env/secret rules implemented and tested; plugin executable digest verified per D64 #1/#10/#12; core owns authoritative events/diagnostics/artifacts/exit.
- **Phase 2a-2 — core and trust capabilities:** vcpkg and Conan DependencyProviders (native manifests/locks truth, no transcription, provider contribution protocol D64 #3); Docker/Podman ExecutionProvider (digest lock, UID/mount/network/platform, host-side copy/link rule); narrow managed tool store (`polyorch tool install <name>@<version>` for `pixi`, optional `uv` only; pinned catalog URL+SHA-256, explicit only, mirror match, atomic locked cache, `list|verify|remove`, frozen verify-only); parallel scheduler (`--jobs N` default 1, persistent token pool + GNU Make FIFO jobserver server + bounded-adapter capability else exclusive, output/resource conflict serialization, `exclusive` adapters/tasks, fail-fast/`--keep-going` per D64 #9); GitHub Immutable Releases + Artifact Attestations (OIDC/Sigstore, wrapper optional verify/print) and Docker buildx attestations+digest (source verification in 0a/2a-2); conda EnvironmentProvider; additive CI exporters from stable schemas (`--diagnostics-format sarif`, `--test-report junit`, documented mappings; NDJSON remains canonical); MCP server adapter after machine contract stability; explicit `polyorch migrate` contract scaffold. Xrepo stays on-demand in Phase 2b per D61/R6; demand-backed channels are Phase 2b per D61/R3.
- **Phase 2b — language breadth by real fixture order:** Python PEP 517/uv, Node/pnpm workspaces, dotnet/NuGet, Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild, Colcon/ROS 2; LuaRocks only real rockspec; Xrepo only on real demand (single ownership per D61/R6); TUI thin frontend after MCP/contract stability (upgraded under D78 to executable line/streaming frontend and D80 to full-screen targets UI with `--plain` fallback, reusing the CLI engine); demand-backed release channels one at a time only after recorded demand evidence/owner/credentials/rollback (D61/R3); each adapter needs real fixture + contract tests before mainline.
- **Phase 2c — platforms by CI evidence:** Linux arm64 -> macOS (x64/arm64 runner(s) named with owner/cost before implementation) -> Windows x64; each requires named CI runner ownership/cost and verification before claims; implements structured platform prerequisite schema/probe/ELF validation per D62/S4 and D64 #13 (dynamic glibc tuple, GLIBCXX/CXXABI symbol families, static/musl, kernel/distro predicates, e_machine/class, non-ELF policy); unsupported valid platform SKIP exit 3 vs prerequisite failure exit 2 vs unknown platform exit 2 (D64 #9); no loongarch64/riscv64 claims without CI evidence; IDE thin CLI/JSON adapter after TUI.
- **Cross-cutting clients (one owner wave):** MCP server adapter first after machine contract stable in 2a-2; TUI thin frontend in Phase 2b after MCP (D78 adds executable line/streaming frontend; D80 adds full-screen targets UI with `--plain` fallback over the CLI engine); IDE thin CLI/JSON adapter next in Phase 2c (no DAP); Web deferred (future loopback read-only + token for writes); MCP/IDE never own subprocesses/credentials and the TUI frontend reads no credentials, launches only the current executable through the existing engine, and introduces no duplicate scheduler/redaction; no LSP/debugger/full Docker UI; update PLAN/outline consistently.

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
| Hidden environment drift (implicit system provider, PATH) | Explicit provider selection; system/non-hermetic allowed only normal/`--locked` when explicitly selected, rejected in `--frozen`; injection-contract PATH (D51 lesson) |
| Frozen vs fresh CI confusion | Two-mode contract (`--locked` lock-immutable + locked provisioning; `--frozen` locked+no PolyOrch network/download/install/environment/lock writes+locked/verified providers; host not claimed OS-hermetic); tests for planted drift and non-hermetic lock |
| Task secret/path leakage | Confined copy rules, `pass_env`/`secrets` allowlists, fixed env precedence, redaction tests, release guard script digests and dirty-source block |
| Checksum overclaim / wrapper supply chain | Docs state SHA-256 integrity only; dependency audit/license manifest gate; GitHub Actions pinned by SHA + least-privilege token/protected tags; Phase 2 attestations/signing + tampered/missing/offline verification; wrapper cache lock/atomic checksum/offline behavior and dev-override rejection tested |
| Parallel oversubscription | v1 sequential core execution with native tool parallelism; Phase 2 opt-in `--jobs` with conflict tests |
| Historical docs drift/unsupported claims | Fix O2/O4/O5 status and keep next-gen docs authoritative for new line; governance gates |
| Single host/OS baseline | v1 Linux x64 only; expand only with verified CI runners; platform capability explicit |

## 9. Open Items (Not Yet Ruled / Deferred)

- Branch/cutover: LR1/LR2 resolved working branch `next` and the 90-day post-v0.1.0 old-line maintenance window then archive/freeze; remaining execution items are concrete governance/CI workflow separation, recording the exact cutoff date at v0.1.0, and final migration guide content in T0A-1/T1B-4.
- Phase 0a concrete field/key spellings and numeric tables: LR4 delegates proposed defaults (protocol error-code numbers/version table, platform prerequisite parser/grammar/ELF scanner, diagnostics registry, JSON Schema draft/tooling, limits, schemas/benchmark protocol) to T0A-5 with DESIGN/draft-schema/fixture/validator evidence and review; architecture/external/license/cost decisions still return to the user one by one. Benchmark baseline numbers are measured in 1b; thresholds need a later ruling.
- Release governance: LR5 resolved DCO sign-off (no CLA adopted), license transition note, and solo-maintainer release credential policy note (D71 waiver); remaining operational items are actual GitHub release credentials/protected environment setup, exact `actions/attest` workflow/wrapper verification UX (Phase 2a-2), Immutable Release availability check, cosign/minisign trigger, Actions pinning/least-privilege ownership. Primary-source citations for GitHub Immutable Releases/Artifact Attestations and Docker buildx attestations/digest are recorded in DESIGN §11 (T0A-5, checked 2026-12-21) and re-verified in T2A2-5.
- D66 governance: LR3 resolved AgentsKit as submodule tool with a license gate before public distribution/archiving or pack/template copies; T0A-8 user ruling 2026-12-21: do not push local upstream commits `a27213d`/`8002e14` (approved local carry policy; pin `8002e14` recorded in `docs/governance/agentskit-status.json`); user adjudication 2026-12-22 (D71): same author, MIT license, public distribution/archiving allowed, pack/template copies remain a separate ruling; future opt-in pack ruling and later AgentsKit MCP launcher/catalog/codegraph `1.6.7` evaluation remain open.
- Managed tool store exact catalog entries/update automation/cache path per OS (Phase 2a-2 policy R2 resolved; implementation there).
- QuickJS: LR9 resolved named owner/advisory watch, bounded nightly fuzz + ASan/UBSan with corpus/crash triage/retention, and a reviewed CVE re-vendor/regression/notices/lock-provenance path (no auto-follow latest); remaining values (snapshot digest/patch owner names, fuzz duration/corpus paths, toolchain pin) are recorded in T0A-4/T0A-7.
- CI runners/images: LR6 resolved GitHub-hosted runners with pinned image/toolchain digests first, per-new-platform owner/cost recorded before implementation, and dedicated/self-hosted only on measured need plus ruling; remaining concrete runner names, costs, pinned Linux x64 compatibility build image/old-glibc smoke image/minimal release-smoke image digests are recorded in T0A-7/T1B-1/T1B-2/T2C.
- Demand-backed channels/Xrepo: LR7 resolved a mandatory recorded demand record (requester/use case, target link or rockspec, owner, credentials, rollback), one channel at a time, and explicit user deferral ruling when no demand exists; actual demand records are required only when a channel/Xrepo task is proposed (T2B-8/T2B-10).
- D65 bootstrap: LR8 resolved exact pinned `rustup-init` version+SHA-256 with named update owner/procedure, clean-container per-distro package-manager matrix, mirror endpoint revalidation, optional Dev Container docs, and no private Zig compiler without demand plus ruling; exact values/commands are recorded in T0A-3/T1B-4.
- Phase 0a closure ledger: §12.1a must be filled with owner, resolved value/DESIGN section and verification evidence for every G0a item before G0a; §12.1b later-gate items need only a recorded owner/disposition at G0a.
- D78 examples/TUI/language rulings (2026-12-22): dual-track dogfood config + public multi-language example workspace; executable thin TUI reusing the CLI engine; core five stacks first, with Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild, and Colcon/ROS 2 public examples deferred; implementation landed on branch `next` under the D78 plans with local verification (G2c/G3 still pending; no public release/remote CI claim). D80 (2026-12-23) ruled and landed the full-screen interactive TUI under `docs/plans/d80-fullscreen-tui/PLAN.md` (A1-A13 evidence in `docs/governance/d80-tui-evidence.md`); D81 (2026-12-23) added mouse/scrollbar interactions, responsive layouts, unified Workspace Outline Targets+Tasks with Needs/Used by, log wrap/follow, details scroll, and Action Palette under `docs/plans/d81-tui-usability/PLAN.md` (evidence `docs/governance/d81-tui-evidence.md`).
- Phase 3 items remain evidence-gated with defined measurement formulas but thresholds/implementation require new ruling (cache/affected/remote/WASM/offline mirrors/Bundle+CAS/SBOM/Starlark/Bazel evaluation); 2026-12-23 trigger assessment found no T3-1..8 trigger met with current local evidence; formula v2 landed so T3-1 needs real declared-input evidence; T3-9 ruled A and landed (same-context 1.5x regression gate, advisory mismatch; see [`docs/governance/t3-9-evidence.md`](../../governance/t3-9-evidence.md)); G3 stays pending for T3-1..8.
- Historical current-line open items (T-H7 legacy knob removal, python face beta, Rust deferred register, O2/O5 whitepaper claim cleanup) remain on old line; O4 closed in history archive.
- Resolved by D64 (closed): lock portability/multi-platform/QuickJS placeholder; frozen/hermetic/probe purity; artifact handoff/provider composition; config schema closure/matrix/metadata/native/process fields; v1 adapter/provider contracts + capability fields; QuickJS source/version/security/notices; JS host API/module/determinism/limits; fs/archive security; scheduler/jobserver/determinism/output conflicts/timeouts/cancel/exit matrix/workspace lock/backpressure; provenance/artifact digest/redaction/release guard; CLI/schema/diagnostics/version table; plugin config/trust/JSON-RPC protocol; phase split/init/doctor/dependents/cache-key readiness/measurement/governance.
- Resolved by D65 (closed): contributor/end-user bootstrap split; single root `bootstrap.sh` for v1 Linux x64; `-h`/flags/exit codes; A+ system compiler detection/prompt/install/noninteractive flag/no-mutation flag; existing virtual env reuse; no default Zig/Pixi/Nix; optional Dev Container; pinned rustup-init/toolchain/Cargo.lock/MSRV; opt-in invocation-scoped China mirror; bootstrap separate from runtime `--frozen`.
- Resolved by LR1-LR9 (2026-12-21, user-adjudicated one by one): branch `next`; 90-day post-v0.1.0 old-line maintenance then archive/freeze; AgentsKit internal + license gate; T0A-5 technical defaults delegation; DCO + solo-maintainer credential waiver (D71); GitHub-hosted runners/pinned images first; strict demand gate for channels/Xrepo; pinned rustup-init with owner/clean-container matrix; active QuickJS CVE/fuzz maintenance.

## 10. Definition of Done (Phase 1 / v0.1.0)

- [ ] Phase 0a/0b gates passed: branch topology/cutover/migration policy and D66 governance carrier, dual license, workspace skeleton + vendored QuickJS 2026-06-04 build lane/security plan (CVE floor/fuzz/ASan/UBSan/notices), seven schema/registry files with lint/golden/example validation/four-face fixture skeleton, benchmark protocol, docs contradiction cleanup, 0a closure ledger complete.
- [ ] `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked` and the CI MSRV job green on Linux x64; cgroup/openat2 fallback tests where applicable; ASan/UBSan/fuzz regression lane for QuickJS.
- [ ] Contributor bootstrap: root `bootstrap.sh -h`/`--help` side-effect-free exit 0, unknown arg exit 2; clean Linux x64 container first-run builds via A+ system compiler (interactive/`--install-compiler`), non-interactive missing-compiler exit 1 without mutation, `--no-install-compiler` never mutates; existing `CC`/virtual env skips install; broken compiler compile+link probe fails distinctly; no system upgrade/rc/global Cargo-config writes/compiler overwrite/`curl|sh` compiler download; pinned rustup-init SHA-256 verified; `rust-toolchain.toml`/`Cargo.lock`/MSRV in place; binary path/next steps printed; default debug `cargo build --locked` and `--release` build; `--mirror cn` invocation-scoped without user/repo config writes; rerun idempotent; old-line governance bootstrap absent on `next`.
- [ ] JSON Schema files (config/lock/query/events/diagnostics + registry/provenance) and golden snapshots committed; four-version contract table verified; unknown-field/enum tolerance and config strict-unknown tests; `polyorch schema --json` exports all.
- [ ] Fixture builds/tests through CMake/Cargo, built-in copy/link, embedded QuickJS JS task via `polyorch.fs` + `.d.ts`, Pixi env with typed bindings, canonical platforms, typed needs + artifact handoff/provider contribution; operation registry parity across TOML/leaf CLI/JS host; runner limits/determinism/module confinement/cancellation; no shell/std/os/bytecode/external interpreter.
- [ ] Lock (portable per-platform, JCS, concrete QuickJS, no host paths/executable digests/output content digests, informational versions excluded), `env install --locked`, `--locked`/`--frozen` negative tests (drift, non-hermetic, missing tool/env, system substitution, dev override); host A lock validates on host B different path; patch version no churn; QuickJS mismatch rejected.
- [ ] CLI/machine contract: selectors/operands/flags; query single-JSON even on failure; execution NDJSON always ending `runFinished` (including pre-run validation failure); events payload/status enums; diagnostics object+registry+help; exit/status matrix (0-3, cancel/timeout, partial skip, platform boundaries; Phase 2 keep-going); dry-run readonly probe with no configure/mutation; leaf fs args/JSON/lock/exit.
- [ ] Task/fs/script security: copy/link fd-relative confinement/race/symlink/hardlink/special/multi-link/atomic-dir failures; glob/metadata rules; malicious archive adversarial extraction tests for tool store/wrapper; JS host writes only declared outputs and reads confined; secrets precedence/pass_env missing/line/error/stack/chunk-boundary redaction + documented encoded/binary/artifact limits; release guard git porcelain-v2 dirty/untracked/submodule/ignored/dev-override/start-end/output-exclusion and tracked config/lock/scripts lock-match matrix; release marker dev/release/unverified; core recomputes adapter-provided digests; provenance schema/canonical tree golden.
- [ ] Scheduler/lifecycle: v1 sequential; timeout/cancel TERM→KILL, process group+subreaper (+optional cgroup) orphan cleanup; workspace single-writer lock/leaf fs lock/read-only queries; per-run private dirs/log perms/retention; bounded stdout backpressure preserving lifecycle events; `--jobs`>1 rejected until Phase 2; Phase 2 jobserver/bounded adapter tests planned in contract fixtures.
- [ ] Adapter/provider contracts: CMake out-of-tree/native selector/File API lifecycle/readonly vs configure; Cargo package/profile/features/offline flags/JSON messages; process manifest schema reuse; Pixi manifest/lockfile/environment binding + mode mapping; contribution protocol conflict diagnostics; capability card tests.
- [ ] `init` (v1-only template), `doctor` checks/fix hints, `dependents` query, `--verbose`/log paths, cache-key descriptor fields, fresh-CI setup-pixi/docs prerequisites, contributor bootstrap/CONTRIBUTING/mirror/Dev Container docs; no v1-invalid examples in docs/tutorials.
- [ ] Release archive + `.sha256` + exact `.polyorch-version` + tag/Cargo/`.polyorch-version` version-consistency check + wrapper pre-CLI mode/dev-override/`--source`/`--manifest` handling, private cache/secure extraction/re-verify checksum/offline; MIT OR Apache-2.0 + `THIRD_PARTY_NOTICES` (QuickJS MIT + dependency license manifest, notices-presence CI in source/release); integrity-only wording; release only from clean tagged commit; core commands run in minimal smoke image without Rust/C compiler/Python/Node/Lua; release metadata measured Linux compatibility baseline; unconditional old-glibc pinned-image smoke passes; solo-maintainer release credential policy note recorded (D71 waiver).
- [ ] Benchmark protocol run for 100/1k/10k targets with hardware/runner/cold-warm/repeats/statistics/baseline artifact; no invented numeric SLO before baseline.
- [ ] Docs single-source cleanup + CONTRIBUTING/SECURITY/DCO sign-off rules (LR5; no CLA) enforced from recorded cutoff on new commits without rewriting history, license transition note, solo-maintainer credential policy note (D71); D66 AgentsKit MIT license confirmed (2026-12-22); and fetchable submodule pin conditions resolved or explicitly release-blocking (LR3); governance gates (`bash scripts/check.sh --strict`) green; old CMake compatibility absent.
## 11. Evidence Notes (C2)

External facts referenced by this plan (CI tools, lock semantics, protocol precedents,
checksum/attestation limits, task practices, embedded QuickJS/script-engine precedents,
cache/Bundle/client patterns, Linux binary compatibility and structured prerequisites,
dependency authority, toolchain/lockfile patterns, managed-tool/release-channel patterns,
diagnostics/schema evolution, parallel/output practices) are cited with primary-source
URLs and the 2026-12-18 / 2026-12-21 check dates in [DESIGN.md](./DESIGN.md) §11 and the
whitepaper adjudication record (including vcpkg/uv/cc-rs/rustup/mirror/virtual-env sources
for D65). GitHub Immutable Releases/Artifact Attestations and Docker buildx
attestations/digest mechanics are target Phase 2 capabilities from D61/R3; their
primary-source citations were verified and added to DESIGN §11 by T0A-5 (checked
live 2026-12-21), and T2A2-5 must re-verify concrete workflow UX before implementation
(C2). Unimplemented
ecosystem-specific adapter behavior remains TBD until each phase verifies primary
sources (C2).

## 12. Long-Range Task Plan (Execution WBS and Gates)

> This section is the program-level task ledger for the replacement line and the companion
> to §4-§7. Task IDs are stable for test/evidence traceability; completion status lives in
> §12.10 and gate evidence in §14.4. Before a task is dispatched for editing, the
> implementer writes a task brief per `writing-plans` (exact files, interfaces, tests and
> commands) and obtains the explicit Execution Confirmation Gate approval required by
> `.agents/rules/common/development-workflow.md`. §13 defines the automated test
> architecture, §14 defines gate acceptance/evidence, and §15 defines the execution/review
> model. A task is not complete until its tests pass, its gate evidence is recorded, and
> its governing docs/status are written back.

Workstreams: **W0** branch/cutover/governance; **W1** contracts/schemas/diagnostics/
protocol; **W2** core model/planner/lock; **W3** filesystem/operations/script runtime;
**W4** adapters/providers; **W5** CLI/machine/provenance/lifecycle; **W6** tests/CI/release/
benchmark/adoption.

### 12.1 Phase 0a — Foundation and open-contract closure (Gate G0a)

| Task | WS | Deliverable | Depends on | Tests and exit evidence |
|---|---|---|---|---|
| **T0A-1** Branch, cutover, and governance-gate baseline | W0 | Create the long-lived replacement branch `next` (LR1); remove old CMake product tree while retaining governance assets (including D66 carrier); decide and record the fate of `polyorch.sh`, `scripts/gate.sh`, `entry`, `legacy-conventions`, `legacy-gate` and other old-line legs; record 90-day post-v0.1.0 maintenance window, cutover/archive and manual migration policy (LR2); adapt governance allowlists, root docs/AGENTS/CONSTRAINTS and tree-hygiene/inventory rules for the new line | Plan approval | `bash scripts/check.sh --strict` green on the new branch with an explicit required-gate census; no required gate is silently deleted or skipped (C0/C10); replacement/removed legs have planted-violation negative self-tests; tree-hygiene/inventory/AGENTS sync; old product tests are not new-line gates; recorded cutoff/archive policy matches LR1/LR2 |
| **T0A-2** Rust workspace, licenses, toolchain, MSRV | W0 | Root `Cargo.toml`, committed `Cargo.lock`, `rust-toolchain.toml` with concrete stable pin/rustfmt/clippy/minimal profile, workspace `rust-version` MSRV, `LICENSE-APACHE`/`LICENSE-MIT`, fmt/clippy config, skeleton crates per DESIGN §1 | T0A-1 | `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets --locked -- -D warnings`; `cargo test --workspace --locked`; `rust-version` declared and consistent with DESIGN; SPDX/license assertions (CI MSRV job wiring is verified in T0A-7) |
| **T0A-3** Contributor `bootstrap.sh` (D65) | W0 | Root `bootstrap.sh` replacing old governance bootstrap: `-h/--help` side-effect-free exit 0, unknown arg exit 2, failure exit 1; `--mirror cn`; `--release`; `--install-compiler`/`--no-install-compiler`; `CC`/cc/gcc/clang compile+link probe; existing virtual-env reuse; pinned `rustup-init` version/SHA-256 plus update-owner procedure and mirror-endpoint revalidation record on pin/endpoint updates (LR8); no system upgrade/rc/global Cargo config writes; no built-in/private Zig/Pixi/Nix download path | T0A-2, T0A-7 | Fake tool/package-manager tests for every flag/failure path: `-h` no network/tool checks/writes, unknown arg exit 2, non-interactive missing compiler exits 1 without mutation, `--install-compiler` unattended success, `--no-install-compiler` forbids writes, interactive default-Y exact package command then re-probe, broken/header/link probe fails distinctly, existing `CC`/virtual env skips install, no overwrite of existing compiler, no `curl|sh` compiler download, SHA-256 mismatch rejected, binary path/next steps printed, default debug `cargo build --locked` and `--release` build paths work, rerun idempotent; `--mirror cn` invocation-scoped leaving user/repo Cargo/shell config untouched; negative test proves no built-in/private Zig/Pixi/Nix downloader; mirror endpoint revalidation record required when pin/endpoint changes; minimal clean-container smoke wired in the T0A-7 system lane (full package-manager matrix in T1B-4); old governance bootstrap absent on new branch |
| **T0A-4** QuickJS pin, license, build and security lane | W1 | Official Bellard QuickJS `2026-06-04` snapshot under `vendor/quickjs/` with digest, license, patch series, provenance, static C build lane; update/CVE-response owner, observable escalation record and CVE re-vendor drill/checklist (updates lock/provenance/notices/release note and reruns regression/sanitizers; never auto-follows latest); named fuzz targets (parser/module loader/host bridge), ASan/UBSan toolchain pin; historical CVE-floor regression seed; notices entry; nightly fuzz duration/corpus/crash triage path/artifact retention/owner | T0A-2, T0A-7 | Snapshot digest/license/patch verification; workspace build includes vendored QuickJS without external Python/Node/Lua; fuzz/ASan/UBSan lane runs with pinned toolchain and recorded nightly duration/corpus/crash artifacts; historical CVE-floor regression test passes; simulated CVE-update drill verifies re-vendor steps update lock/provenance/notices/release note and rerun regression/sanitizers; negative test proves no auto-follow-latest path; notices entry present; no bytecode APIs used; lane failure emits observable owner escalation record and blocks gate unless explicit user ruling records triage |
| **T0A-5** Close 0a contract fields, drafts, closure ledger | W1 | Resolve and write into DESIGN all D64 field/key spellings and numeric tables, schema/version table, initial diagnostics registry/areas, CLI selector/flag grammar, lock/local-state shapes, platform-prerequisite parser/grammar/ELF scanner choice, limits defaults, release-guard flags, protocol error-code/version tables, benchmark protocol, attestation primary-source notes; create draft seven schema/registry files and representative draft example/negative fixtures; fill §12.1a closure ledger; record fresh-context review and any user adjudication/escalation of architecture/external/license/cost decisions (LR4) | T0A-2, T0A-7 | §12.1a ledger has owner, resolved value/DESIGN section and verification evidence for every G0a item; fresh-context review record and user-adjudication/escalation record exist for LR4 non-delegated decisions; draft schema/example validation passes using `scripts/ci/validate-schemas.py` (created in T0A-7); no unresolved field is smuggled into a frozen schema; DESIGN updated |
| **T0A-6** Docs contradiction cleanup and phase reconciliation | W6 | Fix documented contradictions (diagnostics filenames, `why`/`explain`, `plan build`, `release_check`, tutorials v1-invalid adapters/`web`, historical naming markers); reconcile target-doc phase conflicts for TUI (2b), IDE (2c), Xrepo (2b on-demand), conda (2a-2); keep frozen `docs/whitepaper.md` untouched; make examples/tutorials v1-valid drafts | T0A-5, T0A-7 | C1-C10 governance gates, doc links, i18n, numbering and context-budget green; every example/tutorial validates against draft schema/validator or is explicitly marked future-phase; no conflicting client/Xrepo phase text remains in tracked docs |
| **T0A-7** New-line CI/test/benchmark/evidence skeleton | W6 | Linux x64 new-line CI lane scaffolds with concrete invocations/triggers/pinned toolchains/images/required-check policy: one local entrypoint `scripts/ci/run-lane.sh <fast|msrv|integration|security|system|perf>`; per-lane non-empty expected-suite manifest that fails closed; fast/msrv/integration/security/system/perf scaffolds (lane subjects activated by T0A-3/T0A-4/T1A-11/T1B-1/T1B-2/T1B-3/T1B-4; security lane wires T0A-4-fixed nightly duration/corpus/triage/retention policy); pinned Linux x64 compatibility build image/toolchain digest for release/old-glibc; non-container macOS/Windows runner label/OS image version + toolchain pinning rule; test-directory convention (`tests/contract`, `fixtures`, `negative`, `golden`); gate negative-proof/self-test pattern; validators `scripts/ci/check-gate-evidence.py`, `scripts/ci/validate-schemas.py`, `scripts/ci/check-quarantine.py`; tracked quarantine list contract; benchmark harness scaffold with pluggable/placeholder schema until T0A-5/T0B-4; dependency-audit/license-inventory and Actions-SHA/least-privilege workflows | T0A-2 | All scaffold legs locally callable via `run-lane.sh` and self-tests red on planted violation in isolated temp dirs within bounded runtime; lane manifest rejects empty/missing expected suite; MSRV lane runs `cargo check --workspace --locked` on declared MSRV toolchain and fails on mismatch; `scripts/ci/validate-schemas.py` self-tests pass on isolated temp fixtures created inside T0A-7 (draft schema/example validation remains T0A-5 evidence); evidence validator rejects incomplete passed-gate records, accepts a complete positive record, and parses current §14.4 pending table; quarantine validator rejects missing ruling/owner/expiry or quarantined test used as required evidence; workflow syntax/lint plus pinned-Actions SHA/minimal-permission and non-container runner-label/toolchain pin checks pass; old/new CI flows separated and required checks wired; benchmark scaffold runs in placeholder mode (protocol field emission verified in T0B-4) |
| **T0A-8** D66 AgentsKit governance carrier and release boundary | W0 | Carry the D66 governance system (AgentsKit submodule, schema 3/2 configs, generated/tracked role cards, thin `agents-cli.py`, hubs, MCP runtime/probe, pre-commit staged semantics) on the new line; make submodule pin publish/sync local upstream commits when authorized; if a private/local-only pin remains, record explicit user-approved fetch/carry policy; record AgentsKit license confirmation status and block public distribution, archiving/exposure paths, and pack/template copies while unresolved (LR3); keep no pack/template copies in PolyOrch; record D66 open-item owner/status | T0A-1 | `python3 scripts/agents/agents-cli.py check`, `--staged`, `test_agents.py`, `gate-mcp`/MCP probe pass; tree-hygiene/inventory/generated-tracked pass; fresh-clone/fetch check passes against configured remote or explicit user-approved carry policy is recorded (no unapproved local-only commits); license boundary covers public distribution, archiving/exposure and pack/template copies, and open items recorded in §14.4/§9 and enforced by T1B-1 release checklist |

#### 12.1a Phase 0a closure ledger (G0a only)

Every row below must have its owning task, resolved value / DESIGN section, verification
evidence and G0a gate completed before G0a can pass. Later-gate items are tracked
separately in §12.1b and only require a recorded owner/disposition at G0a.

| Open 0a item | Owner task | Resolved value / DESIGN section | Verification evidence | Gate |
|---|---|---|---|---|
| Branch name, cutover/archive/maintenance policy, old gate/front-door fate | T0A-1 | `next` branch created (LR1); 90-day post-v0.1.0 old-line window + archive/migration policy (LR2; DESIGN §8/D61/R1); old CMake tree removed; `polyorch.sh` retained as governance-only front door (`entry` leg updated); `scripts/gate.sh`/`gate-gen.py`/`ctest.sh`/old bootstrap removed; `legacy-conventions`/`legacy-gate` replaced by `conventions` leg (`scripts/check-conventions.py`, DESIGN §7/§12) | `bash scripts/check.sh --strict` green (see latest result in status/§14.4); `check-conventions --self-test`, `check-entry --self-test`, `check-tree-hygiene --self-test`, `check-inventory --self-test`; tree-hygiene/inventory/AGENTS sync | G0a closed |
| Workspace/licenses/toolchain pin/MSRV | T0A-2 | Rust workspace 7 crates, `Cargo.toml` workspace version 0.1.0 + MSRV 1.85, committed `Cargo.lock`, `rust-toolchain.toml` 1.100.1, `LICENSE-APACHE`/`LICENSE-MIT`, `rustfmt.toml`/`clippy.toml` (DESIGN §1/§12.1) | `cargo fmt --all -- --check` pass; `cargo clippy --workspace --all-targets --locked -- -D warnings` pass; `cargo test -p polyorch-script --locked` 4/4 pass; `bash scripts/ci/run-lane.sh msrv` pass (rustc 1.85.1) | G0a closed |
| `rustup-init` pin/SHA-256/update owner; mirror-endpoint revalidation; minimal clean-container smoke; `--mirror cn` non-persistence; no private Zig/Pixi/Nix downloader; `--release` | T0A-3 | Root `bootstrap.sh` D65 contract; pinned rustup-init 1.29.4 SHA-256 and TUNA/RsProxy mirror revalidation/update-owner record in DESIGN §8 + `scripts/ci/pins.json`; clean-rootfs smoke in `scripts/ci/clean-container-smoke.sh` wired in system lane | `bash scripts/ci/test-bootstrap.sh` 75 checks/0 failures; `bash scripts/ci/clean-container-smoke.sh` PASS (pinned debian:bullseye-slim digest rootfs, compiler from pinned Debian snapshot, fresh HOME downloads rustup/toolchain and builds); `bash scripts/ci/run-lane.sh system` pass | G0a closed |
| QuickJS snapshot digest/license/patches/update owner; fuzz/ASan/UBSan/CVE watch; CVE re-vendor drill | T0A-4 | Vendored official QuickJS 2026-06-04 (snapshot SHA-256 `b376e839...`, VENDOR-MANIFEST, LICENSE, PROVENANCE, CVE-RESPONSE, patches none, THIRD_PARTY_NOTICES); no bytecode/libc/std/os; named fuzz targets parser/module_loader/host_bridge; ASan/UBSan flags; CVE-2025-46687 seed; owner/fuzz/retention policy in `vendor/quickjs/PROVENANCE.md` + DESIGN §8 | `check-quickjs --self-test`/main pass; `test-quickjs.sh` PASS (sanitizer artifacts + injected-failure escalation record); `quickjs-cve-drill.sh` PASS; `cargo test -p polyorch-script --locked` 4/4 | G0a closed |
| D64 field spellings/numeric tables, schema/version, diagnostics, CLI/selector, lock/local-state, platform grammar/ELF scanner, limits, release-guard flags, protocol tables, benchmark protocol, attestation primary-source notes; LR4 escalation review | T0A-5 | DESIGN §12 exact contracts (versions/fields/limits/platform parser/in-tree ELF64 scanner/CLI/lock+local-state/diagnostics 98 codes/release guard/protocol tables/benchmark/attestation citations); drafts 6 `.schema.json` + `diagnostics.json`; fresh review + LR4 delegation/escalation record at `docs/governance/t0a5-contract-review.md`; §9/§11 updated | `python3 scripts/ci/validate-schemas.py` -> ok (6 schema files, 64 fixtures, 7 JSON files); `check-doc-examples` pass; review record lists round-1 findings fixed | G0a closed |
| Docs contradictions/examples/tutorials/target-doc phase conflicts | T0A-6 | Reconciled docs (status/branch wording; TUI 2b / IDE 2c / Xrepo 2b on-demand / conda 2a-2; `why` removed; tutorial/CLI examples fixed to frontend/dist, no task env binding, valid JS host API marker; naming Guild TBD row removed; reuse-first supplier projection updated; frozen whitepaper untouched) | `check-doc-examples.py --self-test`/main ok (all doc TOML examples validate; contradictions clean incl next-gen DESIGN/ARCHITECTURE); tutorial fixture validates in validate-schemas; C1-C10/doc links/i18n/context-budget green via check.sh | G0a closed |
| CI lane entrypoint/triggers/pins/required checks/MSRV lane/build+smoke image digest/non-container runner pin rule/validators/benchmark scaffold | T0A-7 | `scripts/ci/run-lane.sh` + 6 lane manifests; validators `validate-schemas`/`check-gate-evidence`/`check-quarantine`/`check-ci-workflows`/`check-tests-layout`/`check-licenses`/`check-doc-examples`; `tests/quarantine.toml` + test layout; `scripts/ci/pins.json` (toolchain 1.100.1, MSRV 1.85, rustup 1.29.4 SHA, runners ubuntu-24.04/macos-14/windows-2022, debian bullseye-slim digest); pinned-SHA/least-privilege `.github/workflows/{ci,nightly}.yml`; bench harness placeholder; design in `scripts/ci/README.md` and DESIGN §12.6 (benchmark protocol) | `run-lane.sh {fast,msrv,integration,security,system,perf}` all PASS locally; `run-lane.sh --self-test` + each validator `--self-test` red/green; `check-ci-workflows` ok (pinned runners/sanitizer allowlist/required jobs); pinned-image clean smoke | G0a closed |
| D66 AgentsKit carrier, license boundary, fetchable submodule pin/open items | T0A-8 | Carrier passes; `scripts/ci/check-agentskit-boundary.py` + `docs/governance/agentskit-status.json`; user ruling 2026-12-21: no push, local pin `8002e14` under approved local carry policy; user adjudication 2026-12-22 (D71): same author, MIT, public distribution/archiving allowed (pack/template copies still separate ruling; recorded in status) | agents-cli check/`--staged`/test_agents/gate-mcp/MCP probe pass; boundary `--self-test` and main pass; `--release-gate` passes | G0a closed (release boundary tracked T1B-1) |

#### 12.1b Later-gate tracking items (owner/disposition recorded at G0a)

| Later-gate item | Owner task | Required G0a disposition | Closed at gate |
|---|---|---|---|
| Full clean-container package-manager matrix | T1B-4 | Owner/trigger recorded; 0a only runs minimal smoke | G1b |
| Governance adoption docs, DCO sign-off rules (no CLA per LR5), license transition note, solo-maintainer credential policy note (D71 waiver) | T1B-1, T1B-4 | Owner/gate recorded | G1b |
| Release credentials/backup and attestation workflow | T1B-1, T1B-4, T2A2-5 | Owner/gate recorded | G1b/G2a2 |
| Demand-backed release channels and on-demand LuaRocks/Xrepo | T2B-8, T2B-10 | Owner + demand-record trigger recorded | G2b |
| Named CI runner ownership/cost (incl. non-container runner-label/OS-image pins) | T2C-1, T2C-2, T2C-3 | Owner/gate recorded | G2c |
| Managed store exact catalog entries/update automation | T2A2-3 | Catalog pixi 0.87.0 / uv 0.14.0 pinned with upstream SHA-256; maintainer reviewed catalog-bump PR ownership recorded in docs | G2a2 closed |
| Phase 3 measured triggers/rulings | T3-0..T3-9 | Owner/formula pointer recorded in §7/§9 | G3 |

**G0a acceptance:** Linux x64 workspace builds/tests including vendored QuickJS and MSRV;
bootstrap fake matrix, minimal clean-container smoke, mirror/non-persistence/revalidation
and `--release` checks pass; dual license and branch/cutover policy recorded; all §12.1a
rows and D64 open fields are closed in DESIGN with verification evidence including the
T0A-5 fresh-review/user-escalation record (LR4); §12.1b rows have a recorded
owner/disposition; D66 governance carrier, fetchable submodule pin and license/archiving
status recorded; CI lane entrypoint/validators exist with red and positive self-tests;
governance gates are green on the new line. No Phase 1 implementation starts before G0a
and G0b pass.

### 12.2 Phase 0b — Schema/contract freeze (Gate G0b)

| Task | WS | Deliverable | Depends on | Tests and exit evidence |
|---|---|---|---|---|
| **T0B-1** Seven schema/registry files and golden validators | W1 | Finalize `schemas/` files from 0a drafts: six `.schema.json` files (`polyorch`, `polyorch-lock`, `query`, `events`, `diagnostics`, `provenance`) plus `diagnostics.json` registry; schema export/lint/golden harness | T0A-5, T0A-7 | Schema lint/golden tests; config strict-unknown-key tests; all D64 #4 schema fields/selectors (including `requires_host`/`timeout`/`exclusive`/`limits`/`group`/`native`/`process`) validated; machine readers tolerate unknown fields/events/enum values; example workspace validates; invalid fixtures fail with expected diagnostics; no placeholder field names |
| **T0B-2** Diagnostic/CLI/version contract freeze | W1 | Unified selector/command/flag tables; diagnostic object + registry + help; four independent contract/version tables; generated diagnostic/contract docs and CI coverage gate | T0B-1 | Every registry code has definition, coverage test and no ad-hoc emitted strings; forbidden ad-hoc code probe red; version/compatibility matrix golden; query/event/diagnostic object golden; help/remediation consistency |
| **T0B-3** Four-face protocol/config fixture skeleton (pre-freeze) | W1 | Normative JSON-RPC 2.0/stdio method, lifecycle, version, error-code and limit tables; `[plugins.<id>]` config/pinning/trust schema rules; four-face fake external-plugin fixtures and positive/negative fixture table skeleton; final external protocol freeze stays G2a1 | T0B-1 | Fake plugins parse/initialize/shutdown; negative skeleton covers batch, reverse requests, pre-init, version mismatch, malformed/UTF-8/newline, oversize, timeout, crash/EOF, cancel race/response and error mapping; fixture self-tests prove red on violation |
| **T0B-4** Representative fixtures and benchmark protocol | W6 | Minimal valid CMake+Cargo+Pixi+JS workspace fixture; invalid/negative config corpus; benchmark protocol document and machine-readable baseline schema for 100/1k/10k targets | T0A-5, T0A-7, T0B-1 | All valid fixtures validate; invalid fixtures fail on the intended schema/rule; benchmark protocol fields/schema validated against the T0A-7 harness scaffold; probe-purity expectations recorded |

**G0b acceptance:** seven schema/registry files (six `.schema.json` plus
`diagnostics.json`), golden/tolerance/strict-config/example/invalid-fixture tests pass;
four-face fixture skeleton and negative tests exist; benchmark protocol/fixture skeleton
exists; core schemas/CLI/diagnostics/query/events/provenance are frozen; external
protocol remains skeleton-only until G2a1;
freeze is recorded in decisions/plan. After G0b, frozen contract changes follow
additive/version rules only unless a new ruling explicitly reopens the gate.

### 12.3 Phase 1a — Core vertical slice (Gate G1a)

| Task | WS | Deliverable | Depends on | Tests and exit evidence |
|---|---|---|---|---|
| **T1A-1** Config/model/parser | W2 | `polyorch-config`: closed static TOML schema, targets/tasks/bindings/platform sets/plugins placeholder, typed needs, canonical artifact-ref grammar, single primary adapter, selectors, path rules, canonical platform table; all task kinds/native/process fields | G0b | Unit/golden/negative tests: unknown keys, absolute/escaping paths, illegal selectors/refs/verbs, duplicate edges/ids, cycles, ambiguous bare ids, multiple providers/fallback, free-form metadata, TOML conditions/interpolation/`[workspace] members`/singular `[target.*]`, `requires_host`/timeout/exclusive/limits/group/native/process validation, adapter-selector native-name checks |
| **T1A-2** Graph/planner/artifact handoff | W2 | Deterministic topological+lexicographic planner, platform slices, typed edge semantics, artifact locator/consumer binding, provider contribution protocol/conflict diagnostics, fake adapter/provider seams | T1A-1 | Graph/plan golden; cycle/duplicate/ambiguous tests; platform matrix and unsupported-SKIP behavior; contribution conflict/missing/duplicate tests; artifact handoff/locator round-trip and spoof tests |
| **T1A-3** Lock/modes/probe purity | W2 | `polyorch-lock`: portable per-platform resolution lock, JCS canonical identity, local-state/provenance separation, `--locked`/`--frozen`, `env install --locked`, preflight, system explicit non-hermetic | T1A-1, T1A-2 | JCS reformat invariance; host-A lock validates on host-B different path; lock schema/content asserts NO host paths, executable digests, artifact/output content digests; patch-version no-churn; resolution-affecting change fails; QuickJS version/snapshot mismatch rejected; system substitution rejected; fake-provider traces prove PolyOrch performs no network/materialization/install under frozen; `--locked` calls materializeLocked; Pixi `--frozen` never used as freshness substitute; Cargo `--locked` vs `--locked --offline` mappings; plan/dry-run only read-only probes, no writes/execution; logs/provenance/output writes still allowed under frozen |
| **T1A-4** Fs confinement, operations registry, copy/link | W3 | fd-relative confinement layer (`openat2`/dirfd fallback), single Rust op registry, TOML/leaf CLI/JS host parity, copy/link rules, secure archive-extraction primitives plus shared adversarial archive corpus/spec for tool store and release wrapper (wrapper implements equivalent pre-download rules without calling the un-downloaded binary) | T1A-1 | Escape/symlink-swap/TOCTOU/concurrent-parent-swap, Linux dirfd-fallback path, special/multi-link, symlink-inside-vs-outside, hardlink same/cross-device/permission diagnostics; atomic replace only file/symlink/empty dir and non-empty failure/no merge; exec bits preserved/setuid stripped/no owner-xattr-ACL; glob/exclude determinism; adversarial archives (absolute/`..`/drive-path/symlink/hardlink/device/FIFO/setuid/zip-bomb/oversize/permission sanitize/cleanup); operation parity TOML/leaf CLI/JS host |
| **T1A-5** Embedded QuickJS runtime and host API | W3 | `polyorch-script`: static embedded runner, resource limits, deterministic UTC/clock/random/TZ, workspace-only ES module loader, complete minimal `polyorch.fs`, read-only task context/log/error mapping with secret redaction, generated `polyorch.d.ts` | T0A-4, T1A-4 | Module relative import success and bare/absolute/`..`/escaping-symlink/dynamic-import rejection; `std`/`os`/bytecode/shell/network unavailable; writes only declared outputs and workspace-confined reads/escape failure; limits time/memory/stack/ticks/log buffer and overrides; determinism fixed seed/TZ/clock; cancellation/process-tree cleanup; JS thrown-error/stack/log secret redaction; fuzz/ASan/UBSan; `.d.ts`/interface conformance |
| **T1A-6** Built-in adapters | W4 | CMake, Cargo, process adapters with capability cards; CMake out-of-tree enforcement/File API lifecycle/native selectors/pack install; Cargo metadata/package/profile/features/JSON messages/offline flags; process reuses task schema subset; `build/test/pack/clean/run` verb semantics | T1A-2 | Fake adapter contract tests plus real CMake/Cargo fixtures; source-tree binaryDir rejected; readonly-vs-configure separation; artifact locators/test-outcome/diagnostic mapping; Cargo default-members printed; `pack install` and `pack/clean/run` behavior; explicit `--locked` vs `--locked --offline` mappings; process manifest schema reuse |
| **T1A-7** EnvironmentProvider (Pixi/system) | W4 | Pixi typed binding (manifest/lockfile/environment), explicit system non-hermetic provider, host-PATH discovery/version recording, locked materialization vs frozen verify-only, provider contribution composition | T1A-2, T1A-3 | Fake-provider command checks: PolyOrch frozen performs no install/rewrite/network; `--locked` materializeLocked; Pixi `--frozen` not used as freshness substitute; Pixi manifest/lock validation; system only appears when explicitly selected; no silent fallback; contribution merge/conflict diagnostics |
| **T1A-8** Provenance/artifacts/secrets/release guard | W5 | Core-computed canonical tree SHA-256, artifact/provenance records, private run dirs (0700) and files (0600) with atomic writes, secret precedence + streaming literal redaction, exact git porcelain-v2 release guard start/end, release marker | T1A-2, T1A-3, T1A-4 | Digest golden (sorting/exec/symlink/ignore timestamps-owner/order/special reject); input glob expansion; core recomputes/ignores spoofed adapter/plugin digests; secret precedence/secrets-over-pass_env/missing pass_env/missing secret failures; core task/process ambient host environment excluded unless explicitly in `pass_env`; chunk-boundary/line/error/stack/multiple-secret redaction + documented encoded/binary/artifact non-guarantees; release-guard matrix (staged/unstaged/untracked/ignored/submodule modified-untracked-HEAD mismatch/dev override/no git/output exclusion/start-vs-end change) plus tracked config/lock/scripts checks and lock-match failure; release marker dev/release/unverified; schema golden/tolerance; fs/cache atomic-write ENOSPC/signal-crash recovery and cache stale-lock recovery |
| **T1A-9** Scheduler/lifecycle/workspace state | W5 | v1 sequential deterministic execution, timeout/exclusive fields, cancel/timeout TERM-grace→KILL with process-group/subreaper/optional cgroup cleanup, workspace single-writer lock, leaf-fs lock, private logs/run dirs, bounded backpressure, `--jobs>1` rejection | T1A-2, T1A-4 | Sequential ordering golden; timeout/cancel/double-fork orphan sweep; optional-cgroup fake test; concurrent mutating invocation exit 2; workspace single-writer stale-lock recovery after crash; leaf-fs lock and concurrent read-only queries; stalled stdout preserves lifecycle events, coalesces only taskLog, bounded memory/no deadlock; log permissions/retention |
| **T1A-10** CLI and machine contract | W5 | All v1 command surfaces/selectors/flags (`graph/list/describe/plan/doctor/env show/artifacts/explain/dependents/schema/build/test/pack/run/clean/env install/init/fs copy/fs link`), query single-JSON, NDJSON ending `runFinished`, 0-3 exit/status matrix, cache-key descriptor fields; command plumbing for init/doctor/dependents (final templates/check catalog/adoption tests in T1B-4) | T1A-3, T1A-5, T1A-6, T1A-7, T1A-8, T1A-9 | Selector/operand/flag-conflict tests; failure query still emits single JSON `data:null`; pre-run failure emits only terminal `runFinished`; event/status enum golden; full exit/status matrix incl partial SKIP/cancel/timeout/platform boundaries and v1 rejection of Phase 2 flags (including --keep-going); schema export completeness; diagnostics/help consistent; cache-key descriptor schema/assertions; secret-free JSON |
| **T1A-11** End-to-end vertical fixture and suite integration | W6 | One real CMake+Cargo+Pixi+JS workspace travelling query→plan→build/test/pack/run/clean→copy/link→JS task→lock→env install locked→frozen pass/planted failure→provenance; all test layers wired into CI | T1A-5, T1A-6, T1A-7, T1A-10, T0A-7, T0B-4 | Full-chain fixture golden; planted frozen drift/invalid config/missing tool/dirty source fail with expected diagnostics; no external interpreter; all required new-line + governance gates green; fresh-context review of whole range |

**G1a acceptance:** the vertical fixture runs end to end; lock/frozen/probe purity,
filesystem/script/archive adversarial suites, provenance/release-guard, CLI/exit/
diagnostics, adapter/provider contract tests all pass; every new gate/leg has an observed
negative proof. Phase 1b starts only after G1a review.

### 12.4 Phase 1b — Release, hardening, adoption (Gate G1b / v0.1.0)

| Task | WS | Deliverable | Depends on | Tests and exit evidence |
|---|---|---|---|---|
| **T1B-1** Release pipeline, wrapper, notices, supply-chain gates | W6 | GitHub Releases Linux x64 archive built in the pinned Linux x64 compatibility build image + `.sha256` + `.polyorch-version`; wrapper pre-CLI locked/frozen/dev-override plus `--source`/`--manifest` parsing, private cache, secure extraction/reverify/offline; `.polyorch-version` exact/optional policy and version consistency tag/Cargo/`.polyorch-version`; dual-license files included/verified (created in T0A-2), `THIRD_PARTY_NOTICES` (QuickJS MIT + dependency license manifest), notices-presence CI; dependency audit/license gate; GitHub Actions pinned by SHA, least-privilege `GITHUB_TOKEN`, protected tags/environments; D66 license/submodule release gate; solo-maintainer release credential policy note (second-custodian/drill waived by D71; no secret values printed); integrity-only wording | T1A-11, T0A-7, T0A-8 | Release only from clean tagged commit and passing release guard; tag/Cargo/`.polyorch-version` mismatch blocks release; checksum mismatch/malicious archive rejected; cache permissions/concurrent lock/interrupted download/partial extraction cleanup/ENOSPC/signal recovery/offline/reverify; wrapper pre-download `--source`/`--manifest`/mode parity and `.polyorch-version` exact/optional tests; release guard rejects dirty/untracked/submodule/dev-override/tracked-config-lock-script mismatch; core commands run in minimal smoke image without Rust/C compiler/Python/Node/Lua; notices and dependency license manifest present in source and archive; D66 license/pin condition verified (MIT, 2026-12-22); solo-maintainer credential policy record validated with no secret values (D71 waiver) |
| **T1B-2** Old-glibc compatibility baseline | W6 | Pinned old-glibc smoke image digest/toolchain; measured glibc/libstdc++ baseline recorded in release metadata; unconditional old-glibc smoke; no glibc bundling; structured pre-execution platform-prerequisite/ELF diagnostics remain owned by T2C-1 (D62/S4) | T1B-1, T0A-7 | Pinned-image smoke runs unconditionally in CI on the release archive; baseline matches release metadata; no unsupported compatibility claim; no 1b pre-execution ELF diagnostic promise |
| **T1B-3** Benchmark baseline | W6 | Benchmark harness run for 100/1k/10k synthetic targets: runner class/CPU controls, hardware/OS/runner, cold/warm procedure, >=5 repeats, median/min/max/memory peak including child processes, timeouts/resource caps for 10k, checksummed baseline artifact path/schema, re-baseline invalidation policy | T1A-11, T0B-4 | Repeatable baseline run and artifact checksum; results machine-readable; no numeric SLO/regression threshold invented before T3-9 ruling |
| **T1B-4** Adoption, docs, onboarding, governance, cutover | W6 | Final `init` template; `doctor` checks/fix hints; `dependents` query golden; log paths docs; all tutorials/examples v1-valid; CONTRIBUTING/SECURITY/fresh-CI setup-pixi/Dev Container/mirror persistence/migration guide/old-line maintenance+archive policy (90-day post-v0.1.0 window per LR2); full clean-container package-manager matrix; DCO sign-off rules/CI check (LR5; CLA not adopted) enforced on new commits from a recorded cutoff without rewriting history; license transition note; solo-maintainer release credential policy note (D71 waiver) | T1A-11, T0A-3, T0A-8 | `init` output validates; `doctor` positive/negative checks; `dependents` query schema/golden; example/tutorial schema validation; full clean-container first-run/rerun/matrix; DCO sign-off check test (unsigned new commit red, signed green, historical commits exempt); solo-maintainer credential record/no-secret check green (D71 waiver); docs/review record for governance deliverables; governance gates green; release checklist/tag and v0.1.0 evidence recorded |

**G1b/v0.1.0 acceptance:** every item in PLAN §10 DoD has executable evidence in §14.4;
release archive/wrapper, minimal smoke image, notices/license manifest/dependency audit,
old-glibc smoke, benchmark baseline, onboarding/migration/governance docs and governance
gates pass; D66 license/pin conditions resolved or release blocked; no old CMake
compatibility API exists in new crates.

### 12.5 Phase 2a-1 — External protocol foundation (Gate G2a1)

| Task | WS | Deliverable | Depends on | Tests and exit evidence |
|---|---|---|---|---|
| **T2A1-1** Final protocol freeze and plugin implementation | W1, W4 | Final normative four-face JSON-RPC 2.0/stdio spec; `[plugins.<id>]` config/pinning/trust implementation; plugin logical identity in portable lock plus local executable digest verification in local state/provenance; lifecycle, version negotiation, error mapping/pluginCode, cancellation race/response rules, stdio discipline; clean launch env/explicit command no PATH/no shell/no download; secret allowlist/missing-secret/redaction; core-owned events/diagnostics/artifacts/exit; plan/`--dry-run` surfaces plugin code-execution boundary | G1b, T0B-3 | Four-face fake external-plugin positive/negative suite complete (batch/reverse/pre-init/version/malformed/UTF-8/newline/oversize/timeout/crash/EOF/cancel-race/late/shutdown/error mapping/pluginCode/event correlation+redaction/spoof recompute/diagnostic ownership); clean-env ambient-variable exclusion; PATH/no-shell/no-download rejection; secret allowlist/missing-secret/error redaction; executable digest mismatch rejected under locked/frozen and tracked by release guard; process-tree kill on timeout/crash/cancel/EOF; plugin cannot emit authoritative `runFinished`/exit/output digests; protocol open item closed with fixture evidence |

**G2a1 acceptance:** all four-face negative fixtures pass; plugin config/lock/trust/env/
secret/digest tests pass; plugin cannot emit authoritative `runFinished`/exit/output
digests; final external protocol freeze recorded.

### 12.6 Phase 2a-2 — Core trust, providers, store, parallel (Gate G2a2)

| Task | WS | Deliverable | Depends on | Tests and exit evidence |
|---|---|---|---|---|
| **T2A2-1** vcpkg/Conan DependencyProviders | W4 | Native-manifest/lock-authoritative providers; contribution protocol composition; conflict diagnostics; fixture workspaces | G2a1 | Real provider fixtures + contract tests: no manifest transcription, lock identity/contribution conflicts, missing tool/no silent fallback, artifact handoff, locked/frozen no network/install, credential/PATH isolation |
| **T2A2-2** Docker/Podman ExecutionProvider | W4 | Digest/image/mount/UID/network/platform contract; host-side copy/link rule; container mount path rules | G2a1 | Fake/real provider tests: digest lock, mount/UID mismatch diagnostics, host-side fs ops, no container writing protected workspace paths, frozen verify-only/no pull/no network, credential isolation |
| **T2A2-3** Narrow managed tool store | W4 | `polyorch tool install <name>@<version>` for `pixi` and optional `uv` only; built-in pinned catalog URL+SHA-256; explicit only; mirror digest match; atomic locked cache; `list/verify/remove`; frozen verify-only; update automation owner | G1b, G2a1 | Catalog/digest mismatch, mirror mismatch, adversarial archive extraction, concurrent/stale lock, private cache perms, offline reverify, PolyOrch frozen never installs/networks, update automation ownership checks |
| **T2A2-4** Parallel scheduler | W5 | `--jobs N` default 1; persistent token pool + GNU Make FIFO jobserver server; bounded-adapter capability else exclusive; output/glob/nesting/resource-key serialization; fail-fast/`--keep-going`; per-task log isolation; deterministic per-task events without global order promise | T1A-9, G2a1 | Fake jobserver/client, token acquire-return, bounded reservation, exclusive unknown outputs, conflict serialization, sibling cancellation/process-tree cleanup, keep-going dependent skip, log non-interleaving, bounded queues, signal cancellation |
| **T2A2-5** Trusted release attestations and verification | W6 | GitHub Immutable Releases + Artifact Attestations (OIDC/Sigstore, SLSA Build L2) + wrapper optional verify/print with offline bundle/trusted root; Docker buildx attestations/digest; primary sources verified/cited before implementation (C2); tampered/missing/wrong-repo/wrong-workflow attestation handling | T1B-1, G2a1 | Attestation workflow tests: valid verify/print, tampered/missing attestation rejected, wrong repo/workflow identity rejected, offline trusted-root/bundle verification; wrapper behavior without hard `gh` dependency; Docker buildx digest/attestation checks; release workflow pinned Actions/least-privilege/protected tag checks |
| **T2A2-6** Conda EnvironmentProvider | W4 | Conda provider per typed binding/contribution/probe rules; no second package lock; native manifests truth | G2a1 | Real/contract fixture: typed binding, probe, locked/frozen no-network/install, contribution conflict, artifact handoff, no silent fallback |
| **T2A2-7** Additive CI exporters | W5 | `--diagnostics-format sarif`, `--test-report junit` mappings from stable schemas; NDJSON remains canonical | T1A-10, G2a1 | Exporter golden mapping tests; unknown-field tolerance; no schema fork; docs updated |
| **T2A2-8** MCP server adapter | W5 | MCP server adapter after machine contract stability; thin client over existing JSON contracts; no subprocess/credential ownership | T2A2-4, T2A2-5, T2A2-7 | MCP smoke/contract tests against stable schemas; no duplicate execution engine; docs/outline updated |
| **T2A2-9** Explicit `polyorch migrate` contract scaffold | W5 | Explicit migrate command only (no auto-edit), future schema migration framework/version dispatch, refusal/error when no migration applies; no v1 silent migration | T1A-10, G2a1 | Command tests: explicit invocation required, no auto-edit, unknown/no-op migration refusal, version-table/contract tests; docs updated |

**G2a2 acceptance:** each provider/store/scheduler/trust/export/MCP/migrate capability has
real or contract fixtures, negative tests, lock/frozen/provenance preservation, and no
silent fallback/second lock/toolchain bundle.

### 12.7 Phase 2b — Language adapters, clients and channels (Gate G2b, per capability)

**Minimum adapter contract suite (applies to every T2B adapter task, T2B-1..8):** real
fixture + capability card; typed selectors/native names; read-only probe vs explicit
configure; artifact locator/handoff; applicable `build/test/pack/clean/run` verbs;
locked/frozen offline/no-network/no-install command checks; native lock identity
rejection; no credential/ambient env leakage; diagnostics/exit codes; provenance/artifact
records; failure/cancel/process cleanup. A task cannot pass with a generic "same suite"
claim without naming and running these cases against its fixture.

| Task | WS | Deliverable | Depends on | Tests and exit evidence |
|---|---|---|---|---|
| **T2B-1** Python PEP 517/uv | W4 | Python build adapter + capability card + real fixture | G2a2 | Adapter contract suite + real fixture |
| **T2B-2** Node/pnpm workspaces | W4 | Node adapter + workspace fixture | G2a2 | Adapter contract suite + real fixture |
| **T2B-3** dotnet/NuGet | W4 | dotnet adapter + fixture | G2a2 | Adapter contract suite + real fixture |
| **T2B-4** Gradle/Android | W4 | Gradle/Android adapter + fixture | G2a2 | Adapter contract suite + real fixture |
| **T2B-5** Flutter/Dart | W4 | Flutter/Dart adapter + fixture | G2a2 | Adapter contract suite + real fixture |
| **T2B-6** SwiftPM/xcodebuild | W4 | SwiftPM adapter + fixture | G2a2 | Adapter contract suite + real fixture |
| **T2B-7** Colcon/ROS 2 | W4 | Colcon/ROS 2 adapter + fixture | G2a2 | Adapter contract suite + real fixture |
| **T2B-8** On-demand LuaRocks/Xrepo | W4 | LuaRocks only with real rockspec fixture; Xrepo only with recorded real-demand evidence (D61/R6, single ownership in 2b) containing requester/use case, target repo/rockspec link, owner, rollback; no adapter credentials required; if no demand record exists, deferral requires explicit user ruling recorded in the gate (LR7) | G2a2 | Recorded demand record (requester/use case, target link/rockspec, owner, rollback) + explicit deferral ruling when no demand + adapter contract suite + real fixture; no credential secret material in record; no speculative adapter surface |
| **T2B-9** TUI thin frontend | W5 | TUI thin frontend after MCP/contract stability; no views for nonexistent features; D78 EX2 upgrades it to executable line/streaming frontend; D80 lands full-screen interactive UI and D81 adds Workspace Outline Targets+Tasks, mouse/scrollbar drag, log wrap/follow, Action Palette (ratatui 0.29/crossterm 0.28.1, `--plain`/disabled line fallback, no duplicate engine/credentials) | G2a2, T2A2-8 | TUI smoke/contract/PTY tests over stable JSON and NDJSON contracts; no duplicate engine; A1-A13 D80 evidence and D81 B1-B9/55 negative proofs in `docs/governance/`; docs/outline updated |
| **T2B-10** Demand-backed release channels (on demand) | W6 | One channel at a time only after recorded demand evidence (requester/use case, target repo/package link, owner, rollback, credential owner/custodian and secret-store reference — never secret values) and explicit user deferral ruling if absent; no broad simultaneous launch (LR7) | G2a2, T2A2-5 | Demand record with requester/use case/target link/owner/credential-owner-custodian/secret-store reference/rollback; secret-scan proves no secret values; channel package/install smoke; rollback procedure test; required gate cannot start without demand record or explicit deferral ruling |

**G2b acceptance:** each adapter task (T2B-1..8) has its real fixture, named
contract/negative test results and capability card; TUI smoke passes after MCP; channels
start only with demand record or explicit deferral ruling; docs claims match fixtures.

### 12.8 Phase 2c — Platforms and IDE (Gate G2c, per platform)

| Task | WS | Deliverable | Depends on | Tests and exit evidence |
|---|---|---|---|---|
| **T2C-1** Linux arm64 + platform prerequisite foundation | W6 | CI runner ownership/cost recorded; platform build/test/release evidence; structured platform prerequisite schema/probe/ELF validation implementation, diagnostics before execution (D62/S4; covered kernel/distro predicates, non-ELF policy); exit 3 vs 2 matrix | G2a2 | Named CI runner + ownership/cost record; platform smoke; glibc tuple/GLIBCXX/CXXABI/static/musl/ELF class-machine probes; incompatible host fails pre-execution exit 2 with stable PLATFORM diagnostic; valid unsupported capability exit 3; no unsupported claims |
| **T2C-2** macOS | W6 | macOS x64/arm64 runner(s) named with owner/cost before implementation; pinned runner label/OS image version + toolchain versions (no floating latest); prerequisite fields/probe | T2C-1 | Named CI runner(s)+cost; pinned runner-label/OS-image/toolchain record; platform smoke; prerequisite diagnostics; exit 3 vs 2 matrix; no claims without CI |
| **T2C-3** Windows x64 | W6 | Windows CI runner named with owner/cost; pinned runner label/OS image version + toolchain versions; prerequisite fields/probe; any authorized `.cmd`/`.ps1` bootstrap must inherit D65 pinned `rustup-init` SHA-256/consent/no-mutation tests and remains gated by explicit ruling | T2C-2 | Named CI runner+cost; pinned runner-label/OS-image/toolchain record; platform smoke; prerequisite diagnostics; exit 3 vs 2 matrix; authorized bootstrap (if any) passes D65-equivalent SHA-256/consent/no-mutation matrix; no unclaimed support |
| **T2C-4** IDE thin CLI/JSON adapter | W5 | IDE thin CLI/JSON adapter after TUI/MCP (no DAP); Web deferred (future loopback/read-only + token for writes); no subprocess/credential ownership | T2B-9 | Smoke/contract tests over stable JSON contracts; no duplicate engine; ordering MCP→TUI→IDE verified; docs/outline updated |

**G2c acceptance:** each platform/IDE task has named CI runner ownership/cost where
applicable, automated verification, diagnostics before execution, and docs that do not
claim support beyond CI evidence; Web remains deferred.

### 12.9 Phase 3 — Measured-trigger candidates (Gate G3)

| Task | WS | Deliverable | Depends on | Tests and exit evidence |
|---|---|---|---|---|
| **T3-0** Measurement/export basis | W6 | Documented opt-in metric formulas over NDJSON events + provenance/artifacts; no silent telemetry; benchmark baseline from G1b | G1b | Formula validation fixtures compute expected metrics from ledger artifacts; export is user/CI-controlled; no hidden collection |
| **T3-1** Task result cache | W2 | Triggered cache design/implementation using Phase 1 cache-key descriptor; store/GC/trust/secrets-excluded rules | T3-0 + measured trigger + new ruling | Trigger evidence + ruling record; cache key/hit/miss/GC/trust/negative tests; no v1 cache surface |
| **T3-2** Affected analysis | W2 | Reverse-dependency/affected analysis | T3-0, T1B-4 + measured trigger + new ruling | Trigger evidence + ruling; correct graph/affected golden and query tests |
| **T3-3** Remote execution/remote cache | W2 | Remote execution/cache meeting hermetic/single-machine saturation triggers | T3-0, T2A2-4, T3-1 + measured trigger + new ruling | Trigger/ruling + hermetic/declare-env/output tests + trust/transport tests |
| **T3-4** WASM light plugins | W4 | WASM plugin mechanism only after real third-party pain and isolation evidence | T3-0, G2a2 (external protocol + real third-party adapters/providers) + measured trigger + new ruling | Trigger/ruling + WASM isolation/API/security tests; no second plugin mechanism before |
| **T3-5** Offline mirrors/SBOM/provenance expansion | W6 | Real enterprise/compliance needs; SBOM may start as provenance/release attachment | T3-0 + measured trigger + new ruling | Trigger/ruling + offline/SBOM/provenance golden/negative tests |
| **T3-6** Bundle/CAS + CacheBackend/BundleStore | W2 | Separate Bundle/CAS manifest/trust/attestation/platform/licensing/GC design; never in lock; no default toolchain bundling | T3-0 + measured trigger + new ruling | Trigger/ruling + Bundle/CAS schema/GC/trust/negative tests; preserve D62/S2 |
| **T3-7** Starlark/Pkl/CUE evaluation | W2 | Evaluation only when >=2 real repos duplicate non-expressible TOML macros and JS is insufficient | T3-0 + measured trigger + new ruling | Trigger/ruling + evaluation report/fixtures; default TOML-only preserved |
| **T3-8** Selective Bazel/Buck2 evaluation | W2 | Evaluation only when measured graph/scheduler bottleneck proves core limits; never wholesale replacement | T3-0 + measured trigger + new ruling | Trigger/ruling + benchmark/limits report; no wholesale replacement |
| **T3-9** Performance SLO/regression thresholds | W6 | Numeric SLO/regression thresholds and daemon/cache/remote decisions only after baseline evidence and new ruling | T3-0 + baseline artifact + new ruling | Baseline evidence + ruling; threshold tests/benchmark policy; no invented numeric SLO before. Ruled A (2026-12-23): same-context 1.5x median time/memory regression gate, mismatch advisory; evidence `docs/governance/t3-9-evidence.md` |

**G3 acceptance:** every candidate has documented formula evidence, measured trigger
record, new user ruling and candidate-specific tests; no candidate code lands before its
ruling.

**2026-12-23 trigger assessment and T3-9 ruling:** [`docs/governance/t3-trigger-assessment.md`](../../governance/t3-trigger-assessment.md)
reviewed archived tutorial/root metrics and the verified benchmark baseline. T3-1..8
have no trigger met with current local evidence; T3-1 needed a formula extension
(verb/command identity and non-null `inputsDigest`), formula v2 now landed, and real
declared-input evidence is still required. T3-9 baseline was refreshed and the user ruled
A: same-context 1.5x median time/memory regression gate with context mismatch advisory
(`docs/governance/t3-9-evidence.md`); it landed in `tools/bench/harness.py`, baseline
policy docs, and the perf lane. G3 stays pending for T3-1..8; no other candidate code
landed.

### 12.10 Task status ledger

Status is updated only at verified completion/gate boundaries; initial state is unchecked.
`plan`/`status`/`decisions` write-back is part of the task/gate evidence.

- [x] T0A-1 branch/cutover/gate baseline
- [x] T0A-2 workspace/licenses/toolchain/MSRV
- [x] T0A-3 bootstrap.sh (D65)
- [x] T0A-4 QuickJS pin/build/security lane
- [x] T0A-5 contract closure/drafts/closure ledger
- [x] T0A-6 docs contradiction and phase reconciliation
- [x] T0A-7 new-line CI/test/benchmark/evidence skeleton
- [x] T0A-8 D66 AgentsKit governance carrier/release boundary
- [x] T0B-1 seven schema/registry files + validators
- [x] T0B-2 diagnostic/CLI/version freeze
- [x] T0B-3 four-face protocol fixture/config skeleton
- [x] T0B-4 representative fixtures + benchmark protocol
- [x] T1A-1 config/model/parser
- [x] T1A-2 graph/planner/artifact handoff
- [x] T1A-3 lock/modes/probe purity
- [x] T1A-4 fs confinement/operations/copy/link
- [x] T1A-5 embedded QuickJS runtime/host API
- [x] T1A-6 built-in adapters
- [x] T1A-7 environment provider (Pixi/system)
- [x] T1A-8 provenance/artifacts/secrets/release guard
- [x] T1A-9 scheduler/lifecycle/workspace state
- [x] T1A-10 CLI/machine contract
- [x] T1A-11 end-to-end vertical fixture/tests
- [x] T1B-1 release pipeline/wrapper/notices/supply chain
- [x] T1B-2 old-glibc baseline
- [x] T1B-3 benchmark baseline
- [x] T1B-4 adoption/docs/onboarding/governance/cutover
- [x] T2A1-1 final protocol freeze/plugin implementation
- [x] T2A2-1 vcpkg/Conan providers
- [x] T2A2-2 Docker/Podman execution provider
- [x] T2A2-3 managed tool store
- [x] T2A2-4 parallel scheduler
- [x] T2A2-5 trusted release attestations/verification
- [x] T2A2-6 conda provider
- [x] T2A2-7 SARIF/JUnit exporters
- [x] T2A2-8 MCP server adapter
- [x] T2A2-9 explicit `polyorch migrate` contract scaffold
- [x] T2B-1 Python adapter
- [x] T2B-2 Node/pnpm adapter
- [x] T2B-3 dotnet/NuGet adapter
- [x] T2B-4 Gradle/Android adapter
- [x] T2B-5 Flutter/Dart adapter
- [x] T2B-6 SwiftPM/xcodebuild adapter
- [x] T2B-7 Colcon/ROS 2 adapter
- [x] T2B-8 on-demand LuaRocks/Xrepo (explicit LR7 deferral ruling; no demand record; see `docs/governance/lr7-deferrals.md`)
- [x] T2B-9 TUI thin frontend (D78 executable line/streaming frontend + target view landed; D80 full-screen interactive UI + `--plain` fallback landed with A1-A13 evidence in `docs/governance/d80-tui-evidence.md`; D81 Workspace Outline/mouse/scrollbar/Action Palette landed with B1-B9 evidence in `docs/governance/d81-tui-evidence.md`)
- [x] T2B-10 demand-backed release channels (on demand) (explicit LR7 deferral ruling; no demand record/secret values; see `docs/governance/lr7-deferrals.md`)
- [ ] T2C-1 Linux arm64 + prerequisite foundation (prerequisite/ELF/exit-matrix foundation and produced-artifact ELF import validation landed; Linux arm64 runner deferred pending owner/cost)
- [ ] T2C-2 macOS (deferred pending named runner owner/cost)
- [ ] T2C-3 Windows x64 (deferred pending named runner owner/cost)
- [x] T2C-4 IDE thin CLI/JSON adapter
- [x] T3-0 measurement/export basis (`docs/derived/metrics.md` formula version 2 (2026-12-23): action key includes `run.command` and cache-repeat F2-F5 require non-null `inputsDigest`; `tools/metrics/export.py`, `tests/fixtures/metrics/`, `scripts/ci/validate-workspace-fixtures.py`; no silent telemetry; T3-1..8 remain pending trigger+ruling, T3-9 ruled/landed)
- [ ] T3-1 task result cache
- [ ] T3-2 affected analysis
- [ ] T3-3 remote execution/remote cache
- [ ] T3-4 WASM light plugins
- [ ] T3-5 offline mirrors/SBOM/provenance expansion
- [ ] T3-6 Bundle/CAS + CacheBackend/BundleStore
- [ ] T3-7 Starlark/Pkl/CUE evaluation
- [ ] T3-8 selective Bazel/Buck2 evaluation
- [x] T3-9 performance SLO/regression thresholds (D85 user ruling A: same-context 1.5x median time/memory regression gate, context mismatch advisory; `docs/governance/t3-9-evidence.md`)

## 13. Automated Test Architecture and CI Lanes

### 13.1 Test layers

| Layer | Location/vehicle | What it proves |
|---|---|---|
| L0 Unit/contract | Rust unit/integration tests under `crates/*/tests/`; `cargo test --workspace --locked` | Parser/types/selectors, lock JCS/content, fs op primitives, digest, redaction, planner, error/exit logic |
| L1 Schema/golden | `tests/golden/`, schema lint/golden harness from T0A-7/T0B-1 | Seven schema/registry files (six `.schema.json` + `diagnostics.json`), strict config unknown keys, machine unknown-field/event/enum tolerance, query/event/diagnostic/provenance golden, version/compatibility table |
| L2 Fixture/integration | `tests/fixtures/`, `tests/contract/`, `tests/negative/` | Real CMake+Cargo+Pixi+JS vertical workspace; fake in-process and external four-face plugins; planted frozen drift/invalid config/missing tools/security failures |
| L3 Adversarial/security | Targeted fixture/unit suites + fuzz/ASan/UBSan CI | fd-relative TOCTOU/symlink/hardlink/special, malicious archive extraction, JS module escape/limits/determinism/error-stack redaction, secret line/chunk-boundary redaction, release-guard matrix, malformed/oversize/timeout/cancel plugin protocol, bootstrap failure paths |
| L4 System/release | CI containers/workflows | Clean-container bootstrap minimal smoke (full package matrix in T1B-4), unconditional old-glibc pinned-image smoke, release archive/wrapper/checksum/offline/minimal-smoke-image smoke, clean-tag release guard, fresh-CI setup-pixi, supply-chain/action-permission checks |
| L5 Performance/measurement | Benchmark harness + artifacts | 100/1k/10k synthetic-target baseline (runner/CPU/hardware/OS, cold/warm, >=5 repeats, median/min/max/memory including children), Phase 3 metric export formula validation |

### 13.2 Required CI lanes, triggers, pins and local gate commands

The new-line CI created in T0A-7 must fix exact invocations, runners/images/toolchains,
artifact paths, PR-vs-nightly triggers and required-check policy in the workflow files,
and expose one stable local entrypoint `scripts/ci/run-lane.sh <fast|msrv|integration|
security|system|perf>` with a per-lane expected-suite manifest that fails closed when
empty or missing. T0A-7 creates callable scaffolds and validators; the real lane subjects
are activated by their owning tasks (T0A-3 bootstrap smoke, T0A-4 QuickJS security lane,
T1A-11 integration vertical, T1B-1/T1B-2/T1B-4 release/old-glibc/fresh-CI system,
T1B-3 perf). The following lane contract is binding:

1. **fast (required on every PR/gate commit):** `cargo fmt --all -- --check`,
   `cargo clippy --workspace --all-targets --locked -- -D warnings`, unit tests via
   `cargo test --workspace --locked`, schema lint/golden, doc links, governance gates
   (`bash scripts/check.sh --strict` on the new line).
2. **msrv (required on every PR/gate commit):** install the declared MSRV toolchain and
   run `cargo check --workspace --locked` (and tests where MSRV supports the test
   toolchain); a failure blocks the merge/gate.
3. **integration (required on every PR/gate commit):** real vertical fixture,
   contract/negative fixtures, CLI/query/event/exit/diagnostic golden, provenance/
   release-guard suites, adapter/provider fixture contract suites.
4. **security (required on every PR/gate commit; extended fuzz nightly):**
   QuickJS ASan/UBSan + fuzz regression runs with the pinned sanitizer/nightly toolchain,
   filesystem/archive adversarial suite, JS host confinement/limits/redaction, secret
   redaction, plugin protocol negative suite. T0A-4 fixes nightly fuzz duration,
   corpus/crash triage path, artifact retention and escalation-owner policy; T0A-7 wires
   and verifies the lane; failure blocks the gate unless an explicit user ruling records
   triage.
5. **system (required on every PR/gate commit touching bootstrap, release/wrapper,
   container, fixture/tool scripts or vendored QuickJS; always required at gate commits and
   tags; nightly full clean-container package matrix):** minimal clean-container
   `bootstrap.sh` smoke at G0a (full package-manager matrix after T1B-4), unconditional
   old-glibc pinned-image smoke, release/wrapper/minimal-smoke-image tests, fresh-CI
   setup-pixi smoke.
6. **perf (nightly/manual baseline; recorded at G1b):** benchmark baseline and artifact
   checksum; records hardware/runner and does not invent thresholds; T3-9 requires ruling
   before becoming a gate.

Rules for all lanes:

- Every lane is callable locally via `scripts/ci/run-lane.sh <lane>` (created in T0A-7),
  has a non-empty expected-suite manifest, and is wired into the repository gate entry;
  CI required checks are configured on the protected branch. An empty/missing expected
  suite fails closed.
- Validators `scripts/ci/check-gate-evidence.py`, `scripts/ci/validate-schemas.py` and
  `scripts/ci/check-quarantine.py` are created in T0A-7 and invoked by the new-line gate
  entry; the quarantine list (`tests/quarantine.toml` with test ID, ruling, owner, expiry)
  is checked for missing/expired entries and for quarantined tests used as required
  evidence.
- Third-party GitHub Actions are pinned by full commit SHA, workflows use least-privilege
  `permissions`, protected tags/environments guard releases, and dependency audit/license
  inventory runs in fast or a dedicated required lane.
- v1 uses GitHub-hosted runners with pinned image/toolchain digests first (LR6); container
  jobs pin image digest, non-container Linux/macOS/Windows jobs pin runner label/OS image
  version plus toolchain versions (no floating latest); each new platform records
  owner/cost before implementation; dedicated/self-hosted runners need measured need plus
  a new ruling.
- A required lane cannot be optional-skipped when a runner lacks a privileged capability.
  Unit/contract fakes are supplemental; the real path (container extraction, CMake/Cargo/
  Pixi fixture, old-glibc, clean container) must run in a named dedicated CI job with
  pinned toolchain/image. cgroup cleanup is optional per D64 #9 and fake-tested unless an
  explicitly ruled dedicated runner is available. If a mandatory real path is unavailable,
  the gate is blocked, not green.
- Logs/artifacts for gate evidence are retained as CI artifacts for at least 90 days;
  concise evidence records live in §14.4 with run ID/checksum references. `status.md`
  carries only the short resident summary within its size cap.
- Test fixtures use isolated temporary directories, prebuilt/cached minimal images where
  deterministic, and never mutate the working tree; self-tests have a bounded runtime.

### 13.3 Negative-proof, determinism, coverage, and quarantine policy

- **Negative proof (C0):** the proof unit is each gate/leg/constraint, not every individual
  unit test. Before a gate/leg is trusted, wrap its check in a tracked self-test that
  plants a violation in an isolated temp workspace and observes the required red failure;
  record the self-test command and red output/artifact in the gate evidence record. A gate
  without an observed negative proof is not accepted. Coverage/unit tests negative-proofed
  by construction (e.g. parser rejection cases) still count as explicit negative cases.
- **Determinism:** timestamps/random/TZ are fixed or excluded from golden comparisons;
  correctness tests do not use retries; a flaky test is treated as red and fixed, or
  formally quarantined only in the tracked `tests/quarantine.toml` list with a recorded
  ruling, owner and expiry date, enforced by `scripts/ci/check-quarantine.py` (fails on
  missing ruling/owner, expired date, or quarantined test used as required evidence). A
  quarantined test can never satisfy a required gate.
- **Coverage:** hard coverage is the contract/boundary/adversarial matrix in §14; critical
  modules (planner, lock, fs layer, script host, provenance/release guard, scheduler) must
  have explicit tests for every boundary/error branch. T0A-7 fixes the coverage tool,
  version, command, report format and whether the baseline is advisory or blocking; until
  then line coverage is not claimed as a gate.
- **No gate weakening:** tests/gates are not relaxed or bypassed to make a change pass;
  any exception needs explicit user adjudication and a plan/decision update.

## 14. Acceptance, Evidence, and Traceability Gates

### 14.1 Binary gate rules

A gate passes only when all of the following are true:

1. Every required task/test in the gate is green on the exact candidate commit and every
   task dependency/gate prerequisite is satisfied.
2. Each new gate/leg has an observed negative proof via its self-test (red on planted
   violation), recorded with the command and red evidence.
3. The §14.4 gate row is completed and passes `scripts/ci/check-gate-evidence.py`
   (created in T0A-7) with exact commands, results, negative proofs, artifact/CI references
   and commit/checksum identifiers; the validator compares the gate's required task set
   from §14.2/§12 tables against completed §12.10 task statuses and rejects a missing task.
4. Governance gates (`bash scripts/check.sh --strict`) and docs consistency gates pass.
5. A fresh-context review of the gate range has no open Blocking finding; unresolved
   disagreements are recorded for user adjudication rather than silently waived.
6. Before executing any task batch, the Execution Confirmation Gate in
   `.agents/rules/common/development-workflow.md` has explicit user confirmation; plan
   approval for this document does not by itself authorize code execution.

§14.2 gate checklists are the normative acceptance checklists. Earlier prose summaries in
§4-§10 and §12 are requirements/ownership descriptions; a T0A-7 consistency self-test
checks task IDs/gate names referenced across sections exist, and drift is treated as a
plan defect. No gate exits with a waiver unless the user explicitly rules a new decision.

### 14.2 Gate checklists

- **G0a:** T0A-1..8 complete; workspace builds/tests with vendored QuickJS and MSRV;
  bootstrap fake/minimal clean-container/mirror revalidation/`--release` tests pass;
  branch/cutover/gates/dual-license/notices basis landed; DESIGN has all formerly open
  schema/protocol/grammar/limit/benchmark decisions and §12.1a closure ledger is complete
  including T0A-5 fresh-review/user-escalation record; §12.1b owner/disposition rows are
  recorded; docs clean; CI skeleton, lanes/pins/triggers, evidence validator and negative
  self-tests exist; D66 governance carrier/license/pin/archiving status recorded; new-line
  governance green.
- **G0b:** T0B-1..4 complete; seven schema/registry files (six `.schema.json` plus
  `diagnostics.json`) + golden/tolerance/strict-config/example/negative tests pass;
  four-face fixture skeleton and negative skeleton pass; diagnostic registry
  coverage/forbidden-ad-hoc gate passes; benchmark protocol/fixture validation passes;
  core freeze recorded (external protocol remains pre-freeze until G2a1); no placeholder
  fields remain.
- **G1a:** T1A-1..11 complete; vertical fixture query→plan→build/test/pack/clean/run→
  copy/link→JS→lock→locked/frozen→provenance passes; all contract/negative/adversarial/
  scheduler/release-guard suites pass; all new gates/legs have red proofs in §14.4;
  fresh review no Blocking.
- **G1b/v0.1.0:** T1B-1..4 complete; release archive/wrapper/checksum/secure-extraction/
  offline/minimal-smoke-image/no-Rust-C-Python-Node-Lua smoke; tag/Cargo/
  `.polyorch-version` version-consistency mismatch test; notices/dependency license
  manifest/audit/action-pin/least-privilege checks; DCO sign-off cutoff enforcement test
  and solo-maintainer release credential policy note (D71 waiver; no secret values)
  verified; old-glibc smoke unconditional; benchmark baseline artifact recorded;
  init/doctor/tutorials/examples/docs/onboarding/governance/migration complete; PLAN §10
  DoD fully evidenced; D66 license/pin conditions resolved or release blocked; no old
  CMake API in new crates; governance green.
- **G2a1:** T2A1-1 complete; all four-face positive/negative fixtures pass; plugin
  config/pinning/digest/env/secret/trust tests pass; final protocol freeze recorded.
- **G2a2:** T2A2-1..9 complete; provider/store/scheduler/trust/exporter/MCP/migrate
  contracts have fixture and negative tests; lock/frozen/provenance invariants preserved;
  no silent fallback or second lock.
- **G2b:** T2B-1..10 complete; each adapter (T2B-1..8) has real fixture + named contract
  suite results + capability card; TUI smoke passes after MCP; channels and on-demand
  LuaRocks/Xrepo pass only with a complete LR7 demand record or explicit deferral ruling
  and no secret values in records; docs do not overclaim.
- **G2c:** T2C-1..4 complete; each platform has named CI runner ownership/cost where
  applicable, diagnostics before execution, exit matrix verification, platform smoke;
  IDE thin adapter ordered after TUI; Web remains deferred; docs match CI evidence.
- **G3:** only for T3-1..9 with T3-0 metric evidence + measured trigger + new user ruling;
  no untriggered cache/remote/WASM/Bundle/CAS/Starlark/Bazel/threshold code.

### 14.3 Requirement-to-task-to-test traceability

| Requirement source | Owning tasks | Primary automated evidence | Gate |
|---|---|---|---|
| D56/D57/D59/D63 architecture, authority and four-face baseline | T0A-6, T1A-1, T1A-2, T1A-6, T1A-7, T1A-10, T1B-4 | Config/four-face contract tests, docs consistency/links/examples, capability cards | G0a/G1a/G1b |
| D58 script/runtime policy (script-runtime parts superseded by D62/S1) | T0A-4, T1A-5 | Embedded QuickJS/no external runtime/no Boa; script tests | G0a/G1a |
| D60 #1-#8 adjudications | T1A-3 (lock), T1A-1/T1A-6 (bindings), T1A-4/T1A-8 (tasks/security), T1A-7/T2A2-3 (tools), T1B-1/T2A2-5 (release), T0B-3/T2A1-1 (protocol), T1A-9/T1A-10 (scheduler/CLI) | Corresponding contract/negative/golden suites in §12/§13 | G0a-G2a2 |
| D61 R1/R2/R3/R4/R5/R6 (R2 host-in-lock and R4 snapshot hint superseded by D64 #1/#9) | T0A-1 (R1), T2A2-3 (R2), T1B-1/T2A2-5/T2B-10 (R3), T2A2-4 (R4), T0B-2/T1A-10/T2A2-9 (R5), T2B/T2C (R6) | Branch/cutover record, store/attestation/channel-demand/parallel/diagnostic/gate tests | G0a/G1a/G1b/G2a2/G2b/G2c |
| D62 S1 script stack/atomic ops | T0A-4, T1A-4, T1A-5 | QuickJS build/security; fs copy/link registry parity/confinement; JS host tests | G0a/G1a |
| D62 S2 Bundle/CAS/cache scope | T3-6 | Trigger/ruling + Bundle/CAS tests; no v1 lock output digests | G3 |
| D61 R5 / schema evolution (explicit migrate, no auto-edit) | T0B-2, T1A-10, T2A2-9 | Version/compatibility matrix; migrate command no-auto-edit/refusal tests | G0b/G1a/G2a2 |
| D62 S3 client ordering (MCP→TUI→IDE; Web deferred) | T2A2-8, T2B-9, T2C-4 | MCP/TUI/IDE smoke/contract tests; docs/outline | G2a2/G2b/G2c |
| D62 S4 platform IDs/structured prerequisites | T1B-2, T2C-1, T2C-2, T2C-3 | Old-glibc baseline/smoke; glibc/GLIBCXX/CXXABI/musl/static/ELF probes; exit 2/3 matrix | G1b/G2c |
| D62 S5 toolchain resolution/managed store | T1A-7, T2A2-3 | Fake provider traces; catalog/digest/mirror/cache/frozen tests | G1a/G2a2 |
| D62 S6 dependency authority/config schema | T1A-1, T1A-2 | Rejected legacy config/auto-infer/conditions/target outputs tests; typed needs/artifact handoff | G0b/G1a |
| D64 #1 lock portability/identity | T1A-3 | JCS/reformat, host A→B path portability, patch no-churn, QuickJS mismatch, no host paths/digests/output digests in lock | G1a |
| D64 #2 frozen/probe purity | T1A-3, T1A-7, T1A-9 | Fake-provider traces, PolyOrch no-write/no-network frozen, Pixi freshness, Cargo flags, system-substitution rejection, readonly probe/plan/dry-run purity | G1a |
| D64 #3 artifact handoff/provider composition | T1A-2, T1A-6, T1A-7 | Contribution conflict tests, artifact ref/locator round-trip, missing/producer/consumer handoff | G1a |
| D64 #4 closed config schema v1 | T0B-1, T1A-1 | Unknown keys, rejected legacy/condition/interpolation/metadata, platform sets, single-provider binding, selector/field validation | G0b/G1a |
| D64 #5 adapter/provider contracts | T1A-6, T1A-7 | Real CMake/Cargo/Pixi fixture + fake contract/capability/pack-install/verb/command-trace tests | G1a |
| D64 #6 QuickJS source/security/notices | T0A-4, T1A-5, T1B-1 | Digest/license/patch checks, no bytecode/std/os, historical CVE floor, named fuzz targets, ASan/UBSan lane, notices presence CI | G0a/G1a/G1b |
| D64 #7 JS host API/runtime contract | T1A-5, T1A-8 | API parity, declared-output writes/workspace reads, module confinement, determinism, limits, cancellation, error-stack/log redaction, `.d.ts` conformance | G1a |
| D64 #8 filesystem/archive safety | T1A-4, T1B-1, T2A2-3 | TOCTOU/symlink/hardlink/special/atomic replace/ACL/exec/strip/fallback; malicious archive extraction; cache permission tests | G1a/G1b/G2a2 |
| D64 #9 scheduler/lifecycle/workspace | T1A-9, T2A2-4 | Sequential order, timeout/cancel/process-tree, optional-cgroup fake, single-writer lock, backpressure; Phase 2 jobserver/exclusive/keep-going tests | G1a/G2a2 |
| D64 #10 provenance/secrets/release guard | T1A-8, T1B-1 | Canonical tree digest golden, spoof recompute, line/error/stack/chunk redaction, release-guard+tracked/lock-match matrix, marker dev/release/unverified, permissions/atomic writes | G1a/G1b |
| D64 #11 CLI/machine/schema/diagnostics | T0B-2, T1A-10 | Selector/flag tests, single-JSON query, NDJSON terminal event, exit/status matrix, schema/diagnostic registry gates, cache-key descriptor | G0b/G1a |
| D64 #12 plugins/JSON-RPC protocol | T0B-3, T2A1-1 | Four-face fake external-plugin positive/negative fixtures, error/cancel/lifecycle/event-redaction, clean env/digest/secret tests | G0b/G2a1 |
| D64 #13 phase sequencing/measurement/governance | §12/§14 all gates, T1A-11, T1B-4, T2A2-5, T2B-10, T3-0/T3-9 | Gate evidence records/fresh review; benchmark baseline; CONTRIBUTING/SECURITY/DCO/license transition/credential backup; channel demand/ruling; Phase 3 trigger/ruling record | all |
| D65 contributor bootstrap | T0A-3, T1B-4 | Bootstrap fake matrix + `--mirror cn` non-persistence + `--release` + clean-container full package matrix; old bootstrap absent | G0a/G1b |
| D66 AgentsKit governance baseline | T0A-8, T1B-1 | agents-cli check/--staged/test_agents/gate-mcp/MCP probe; submodule pin/license release gate; no pack/template copies | G0a/G1b |
| LR1/LR2 branch and 90-day post-v0.1.0 cutover window | T0A-1, T1B-4 | Branch/gate census, recorded cutoff/archive policy, migration guide/archive docs | G0a/G1b |
| LR3 AgentsKit license gate | T0A-8, T1B-1 | Fetchable pin or approved carry record; MIT confirmed 2026-12-22 (D71; public distribution/archiving allowed, pack copies separate) | G0a/G1b |
| LR4 T0A-5 default delegation and escalation | T0A-5 | Validator output, fresh-context review record, user-adjudication record for non-delegated decisions | G0a |
| LR5 DCO/no-CLA and release credential policy | T1B-1, T1B-4 | DCO cutoff check red/green tests, license transition note, solo-maintainer credential policy record (D71 waiver) | G1b |
| LR6 runner policy and non-container pinning | T0A-7, T2C-1, T2C-2, T2C-3 | Pinned image/toolchain/runner-label records and per-platform owner/cost gate | G0a/G2c |
| LR7 demand records and deferral ruling | T2B-8, T2B-10 | Complete demand record, secret-value scan, explicit user deferral ruling when absent | G2b |
| LR8 bootstrap pin/update/mirror policy | T0A-3, T1B-4 | Pinned rustup-init SHA-256/owner record, mirror revalidation record, clean-container matrix, no-download negative test | G0a/G1b |
| LR9 QuickJS maintenance/CVE/fuzz policy | T0A-4, T0A-7 | Owner escalation record, simulated CVE re-vendor drill/no-auto-follow negative test, nightly fuzz/ASan lane wiring | G0a |
| v0.1.0 Definition of Done | T0A-1..8, T0B-1..4, T1A-1..11, T1B-1..4 | PLAN §10 checklist evidence (commands, outputs, artifact checksums, CI runs, §14.4 records) | G0a/G0b/G1a/G1b |

### 14.4 Gate evidence ledger

The table below is the single authoritative gate evidence ledger. While pending, status is
`pending`; at gate close replace the row with the completed record fields:

```text
Gate: G1a
Commit: <sha>
Commands: <exact commands run>
Result: <pass/fail summary per leg>
Negative proofs: <gate/leg -> planted violation -> red command/result/artifact>
Artifacts: <fixture/schema checksum/CI run ID/retention >=90 days>
Review: <fresh-context verdict; open findings or "none">
Open items: <rulings needed or "none">
```

`scripts/ci/check-gate-evidence.py` (created in T0A-7) validates that every passed gate
record has all fields non-empty, valid status/commit, at least one red-proof entry per new
gate/leg, artifact references, and matching gate/task IDs, and that the gate's complete
required task set from §14.2/§12 is present and checked complete in §12.10 (a record with
one valid task but an omitted required task fails). It also has a positive test accepting
a complete record and parses the current §14.4 pending table; missing/incomplete records
fail the new-line gate. Full command logs remain in CI artifacts (`>=90` days retention)
with checksum/run-ID references in the record; `status.md` keeps only a short summary
within its budget.

| Gate | Status | Evidence record (complete at gate close) |
|---|---|---|
| G0a | passed | Gate: G0a<br>Commit: 8720b1d<br>Commands: bash scripts/check.sh --strict; bash scripts/ci/run-lane.sh fast,msrv,integration,security,system,perf; bash scripts/ci/test-bootstrap.sh; bash scripts/ci/clean-container-smoke.sh; python3 scripts/ci/validate-schemas.py; python3 scripts/ci/check-doc-examples.py; python3 scripts/ci/check-quickjs.py; bash scripts/ci/test-quickjs.sh; bash scripts/ci/quickjs-cve-drill.sh; python3 scripts/ci/check-agentskit-boundary.py<br>Result: check.sh ok=34 skip=0 optional_skip=0 fail=0; six lanes PASS locally; bootstrap 75/0; clean rootfs smoke PASS; schemas 6/64/7 ok; quickjs security+drill PASS<br>Negative proofs: check-conventions C1/C2/C5/C6 -> red; check-ci-workflows unpinned/write/latest/runner-pin/job/image -> red; validate-schemas invalid/not/propertyNames/placeholder/malformed/fixture -> red; check-doc-examples invalid/contradiction -> red; check-quarantine missing/expired/evidence/ledger -> red; check-gate-evidence incomplete/unchecked/weak-proof/artifacts -> red; run-lane empty/blank/missing/failing -> red; run-msrv missing/mismatch -> red; test-bootstrap broken probe/sha mismatch/mirror/clang CC -> red; test-quickjs empty seed/corpus/injected failure/compiler pin/UB -> red; boundary license/pin/HEAD/copy/archive-pack -> red<br>Artifacts: schema aggregate sha256:86b09d453c3f932cb11b1b90e3401752aae2cf457743441a7e3dc20093abcf30; docs/governance/g0a-evidence.md; local logs retained 2026-12-21; CI artifact retention 90 days policy in workflows<br>Review: docs/governance/g0a-review.md; 5-role round 1 findings remediated; round 2 fresh re-review no open Blocking after empty-seed fix verified by test-quickjs.sh<br>Open items: AgentsKit public-distribution license not confirmed (T1B-1 blocker); local-only pin 8002e14 under approved carry policy means fresh remote CI clone cannot fetch it (local lane evidence only, no CI-green claim); T1B-4 full clean-container package-manager matrix; Phase 2 attestation workflow UX re-verify |
| G0b | passed | Gate: G0b<br>Commit: 956ee32<br>Commands: bash scripts/check.sh --strict; python3 scripts/ci/validate-schemas.py; python3 scripts/ci/check-schema-golden.py; python3 scripts/ci/check-diagnostics.py; python3 scripts/ci/check-protocol-fixtures.py; python3 scripts/ci/validate-workspace-fixtures.py; python3 tools/bench/harness.py --self-test; cargo fmt/clippy/test<br>Result: check.sh ok=38 skip=0 optional_skip=0 fail=0; 6 schemas 82 fixtures 7 JSON; diagnostics 98 codes/98 samples; protocol 17 skeleton cases; workspace-min + 6 negative configs + benchmark schema ok<br>Negative proofs: schema-golden stale golden/missing expectation/invalid-validates -> red; validate-schemas path/secret/D64/oneOf exact errors -> red (54/54 distinct); diagnostics stale doc/version/contract/ad-hoc/sample -> red; protocol harness planted positive/negative -> red; workspace validator preset/Cargo/Pixi/JS/benchmark/expectation mutations -> red<br>Artifacts: schema aggregate sha256:7f120cdb9a6fcbf3dcedd4a7514dffbdd7c335576e27f084e3a6ae4d224cb14f; schema-freeze golden sha256:e659e194f03af23888b0d22d7ee11197b68d356d213a3720b48eaf193adea89d; docs/governance/g0b-evidence.md; local logs 2026-12-22; CI retention 90 days policy<br>Review: docs/governance/g0b-review.md; 3-role round 1 findings remediated; fresh re-review round 2 blocking cluster fixed in 956ee32; no open Blocking<br>Open items: final external protocol freeze remains G2a1; T1B-1 dependency license manifest still pending; remaining Phase 1+ work |
| G1a | passed | Gate: G1a<br>Commit: 85279d6<br>Commands: cargo test --workspace --locked; cargo fmt/clippy; bash scripts/check.sh --strict; bash scripts/ci/run-lane.sh fast,msrv,integration,security,system,perf<br>Result: 24 test binaries pass including vertical fixture; fmt/clippy clean; check.sh ok=38; integration lane PASS<br>Negative proofs: vertical fixture -> invalid config/lock drift/whitespace invariance/missing tool -> red; g1a review tests -> fake pixi missing/corrupt/native drift/skip matrix/native task/script timeout/cancel/env precedence/release guard/dev override/leaf fs exclude/query envelopes -> red; core/script/adapters suites -> planted adversarial violations -> red<br>Artifacts: source aggregate sha256:6b3bdbc5547d357f5180479194e01f3e42618c82dde4bbd57b24d61a212d155e; docs/governance/g1a-evidence.md; local logs 2026-12-22; CI retention 90 days policy<br>Review: docs/governance/g1a-review.md; round 1 13 blockers and round 2 5 blockers remediated and covered by tests; no open Blocking at 85279d6<br>Open items: Phase 1b release/adoption (T1B-1..T1B-4), Phase 2a-1/2a-2/2b/2c, Phase 3 ruled candidates; AgentsKit public license/public CI pin note remains |
| G1b / v0.1.0 | passed | Gate: G1b<br>Commit: 0c60271<br>Commands: cargo test --workspace --locked; cargo fmt/clippy; bash scripts/check.sh --strict; bash scripts/ci/run-lane.sh fast,msrv,integration,security,system,perf; bash scripts/ci/test-wrapper.sh; bash scripts/ci/test-release.sh; bash scripts/ci/test-release-smoke.sh; python3 scripts/ci/check-release-credentials.py --release-gate; python3 scripts/ci/check-agentskit-boundary.py --release-gate; python3 tools/bench/harness.py --verify-baseline benchmarks/baseline<br>Result: 26 test binaries pass; fmt/clippy clean; check.sh ok=38 skip=0 optional_skip=0 fail=0; all six lanes PASS locally; wrapper 11 groups + release/smoke/old-glibc/baseline PASS; both release gates pass (D71)<br>Negative proofs: wrapper -> bad checksum/malicious archive/dev override/frozen cache/tampered cache -> red; release metadata -> tag/Cargo/.polyorch-version mismatch/dev override/dirty submodule/malicious archive -> red; dco -> unsigned/mismatch/empty-range -> red; smoke -> tampered archive pre-extraction -> red; benchmark -> tampered baseline/checksum -> red; doctor -> missing manifest/plugin/non-executable pixi/non-0700 dir -> red<br>Artifacts: source aggregate sha256:42a3f27269aa63eb90267740cd5c24499ffacc22f1e1511fd641679bb43c0b96; docs/governance/g1b-evidence.md; benchmarks/baseline/SHA256SUMS; local logs 2026-12-22; CI retention 90 days policy<br>Review: docs/governance/g1b-review.md; fresh-context round 1 4 Blocking + optional notes remediated in f497e9c; remaining stale docs block fixed in 0c60271; no open Blocking<br>Open items: Phase 2a-1/2a-2/2b/2c and Phase 3 ruled candidates; no remote push/public v0.1.0 publish; GitHub-hosted CI not run (local lane evidence only; AgentsKit pin local-only carry) |
| G2a1 | passed | Gate: G2a1<br>Commit: fb6dca4<br>Commands: cargo test --workspace --locked; cargo fmt/clippy; bash scripts/check.sh --strict; bash scripts/ci/run-lane.sh fast,msrv,integration,security,system,perf; python3 scripts/ci/check-protocol-fixtures.py --self-test; python3 scripts/ci/check-protocol-fixtures.py; python3 scripts/ci/validate-schemas.py; python3 scripts/ci/check-schema-golden.py; python3 scripts/ci/check-doc-examples.py<br>Result: 27 test binaries pass (16 core plugin tests + CLI plugin contracts); fmt/clippy clean; check.sh ok=38 skip=0 optional_skip=0 fail=0; six lanes PASS locally; 23 frozen protocol cases; 6 schemas/83 fixtures/7 JSON ok<br>Negative proofs: protocol fixture self-test -> planted wrong version/negative branch -> red; core plugin tests -> failing framing/lifecycle/event/digest/process cases -> red; CLI plugin tests -> tampered/missing local-state/executable/commandDigest/marker-plan/tracked executable -> red; schema/doc gates -> stale golden/mismatch -> red<br>Artifacts: source aggregate sha256:367d13028f731cbf5b72dcd8c25fca55c3fba83a15b31b336887191a0a33f4bd; docs/governance/g2a1-evidence.md; tests/contract/protocol/{tables,cases}.json; local logs 2026-12-22; CI retention 90 days policy<br>Review: docs/governance/g2a1-review.md; fresh-context round 1 8 Blocking remediated in 2a0f27f; round 2 residual B7 fixed in 4564714; stale docs fixed in fb6dca4; round 4 no open Blocking<br>Open items: Phase 2a-2/2b/2c and Phase 3 ruled candidates; no remote push/public release; GitHub-hosted CI not run (local lane evidence only; AgentsKit pin local-only carry) |
| G2a2 | passed | Gate: G2a2<br>Commit: 8b26f1a<br>Commands: cargo test --workspace --locked; cargo fmt/clippy; bash scripts/check.sh --strict; bash scripts/ci/run-lane.sh fast,msrv,integration,security,system,perf; python3 scripts/ci/validate-schemas.py; python3 scripts/ci/check-schema-golden.py; python3 scripts/ci/check-diagnostics.py; python3 scripts/ci/check-doc-examples.py; python3 scripts/ci/check-protocol-fixtures.py; python3 scripts/ci/verify-attestation.py --self-test; python3 scripts/ci/check-docker-buildx.py --self-test; bash scripts/ci/test-attestation.sh; bash scripts/ci/test-wrapper.sh<br>Result: 37 test binaries pass; fmt/clippy clean; check.sh ok=38 skip=0 optional_skip=0 fail=0; six lanes PASS locally; schemas 6/83/7; diagnostics 119 codes; protocol 23 cases; wrapper 11 groups; attestation self-tests PASS<br>Negative proofs: providers/exec/CLI -> missing tools/bad digest/mount-UID escapes/native mutation/frozen materialize/tampered manifest -> red; tool-store -> digest/mirror mismatch/malicious tar/unsafe cache/concurrent lock/tampered exe -> red; scheduler core/CLI -> conflicts/fail-fast completed+cancelled sibling/keep-going dependent/jobserver token/bounds -> red; attestation -> tampered artifact+sig/wrong repo+workflow+predicate/missing bundle-root-verifier -> red; exporters/MCP/migrate -> malformed JSON/batch/unknown tool/format/migrate -> red<br>Artifacts: source aggregate sha256:63e127cb9e5cfffe599ca633fb420a46cd9ca7eb9088790a8ef4ffaced829f4d; docs/governance/g2a2-evidence.md; docs/governance/attestation-verification.md; local logs 2026-12-22; CI retention 90 days policy<br>Review: docs/governance/g2a2-review.md; fresh-context round 1 6 Blocking remediated in 8b26f1a; round 2 re-review no open Blocking; non-blocking follow-ups recorded<br>Open items: Phase 2b/2c and Phase 3 ruled candidates; no remote push/public release; GitHub-hosted CI not run (local lane evidence only; AgentsKit pin local-only carry); real remote attestation/Docker-inner-jobserver follow-ups recorded as non-blocking |
| G2b | passed | Gate: G2b<br>Commit: 272ea76<br>Commands: cargo test --workspace --locked; cargo fmt --all -- --check; cargo clippy --workspace --all-targets --locked -- -D warnings; bash scripts/check.sh --strict; bash scripts/ci/run-lane.sh fast,msrv,integration,security,system,perf; python3 scripts/ci/validate-schemas.py; python3 scripts/ci/check-schema-golden.py; python3 scripts/ci/check-diagnostics.py; python3 scripts/ci/check-doc-examples.py; python3 scripts/check-conventions.py; secret scan on docs/governance/lr7-deferrals.md<br>Result: 42 test binaries pass; fmt/clippy clean; check.sh ok=38 skip=0 optional_skip=0 fail=0; six lanes PASS locally; schemas 6/85/7; diagnostics 122 codes; protocol 23 cases; secret scan PASS (no secret literals)<br>Negative proofs: adapters -> missing tools/bad lock formats/wrong Python+Node lock identity/wrong selectors/native nonzero failure/cancel+timeout process-tree/ambient credential leak/secret redaction/fake artifacts -> red; CLI -> Python/Gradle native lock digest mutation under frozen -> LOCK_INPUT_DIGEST_MISMATCH, missing uv -> NATIVE_RUN_FAILED, TUI/IDE unknown+execute/missing selector -> exit 2, platform libc/glibc/kernel/distro/cross-arch ELF/non-ELF/derived GLIBC -> exit 2/3 matrix red before marker/lock<br>Artifacts: source aggregate sha256:c298d2f28e54e3a95b552eb6cd6934294442be1eac05dbfd6c59a9a3d2258aac; docs/governance/g2b-evidence.md; docs/governance/g2b-review.md; docs/governance/lr7-deferrals.md; docs/governance/t2c-local-evidence.md; local logs 2026-12-22; CI retention 90 days policy<br>Review: docs/governance/g2b-review.md; fresh-context round 1 3 Blocking native-command findings remediated in 272ea76; round 2 re-review no open Blocking; Node nested-lock importer follow-up recorded<br>Open items: T2B-8/T2B-10 explicitly deferred by LR7 ruling (no demand records); Phase 2c platform CI runners deferred pending owner/cost (G2c pending; local T2C-1 foundation/T2C-4 landed); Phase 3 measured-trigger candidates; no remote push/public release/GitHub-hosted CI claim; real native language toolchains absent (fake command boundary) |
| G2c | pending | — |
| G3 | pending | — |

A claim without a completed validator-passing record is a proposal, not acceptance. If a
gate fails, the plan status stays at the previous gate; fixes are made and the full failed
gate is rerun.

## 15. Execution and Review Model

1. **Approval and branch:** after explicit user approval of this merged plan, create the
   `next` branch from the agreed baseline and start T0A-1; the old line remains
   maintenance-only. Do not begin Phase 1 implementation before G0b freeze.
2. **Task briefs and confirmation:** each dispatched task has a writing-plans brief with
   exact files, interfaces, tests, commands and expected red/green results. Before any
   multi-step task batch is executed, obtain the explicit interactive Execution
   Confirmation Gate approval; silence or "continue" is not approval. Each task uses TDD
   (failing test → red → minimal implementation → green → refactor), C9 commit shape and
   verification immediately after each change. Update §12.10/§14.4 gate evidence/status/
   decisions at task/gate boundaries, never by hand-editing generated layers.
3. **Ordering and parallelism:** Phase 0a/0b are serial where contracts are shared;
   T0A-7 runs after T0A-2 and before T0A-3/T0A-4/T0A-5/T0A-6 so the lane entrypoint,
   security lane, schema validator and evidence/quarantine validators exist for their
   checks, while T0A-1/T0A-2/T0A-7/T0A-8 may run in parallel where dependencies allow; all
   G0a closure items must finish before G0b.
   After G0b, independent crates/tasks may run in parallel (config/fs/script/lock first,
   adapters/providers/CLI once interfaces are frozen); Phase 2b adapters run in parallel
   only after G2a2 and fixture/contract harness stability; platform T2C tasks are
   sequential in the ruled order. Independent tasks use fresh implementers; each phase
   gate gets a fresh-context whole-range review.
4. **Review cadence:** task-level review checks tests/logic/security/contracts; phase gates
   use a bounded multi-role expert panel (correctness, evidence/devil's advocate,
   security/supply-chain, test/operations, contract/scope) with preserved disagreement;
   Blocking findings stop the gate.
5. **Scope control:** v1 stays within §1 non-goals; Phase 2 additions require plan updates
   and explicit rulings when reopened; Phase 3 requires measured triggers plus a new
   ruling. Do not add cache/CAS/Bundle/WASM/extra runtimes/Web or old CMake
   compatibility to v1. D78 permits an executable TUI thin frontend reusing the CLI
   execution engine (no duplicate engine or credentials; non-TTY/CI execution disabled);
   D80 extends it to the full-screen interactive UI and D81 adds Workspace Outline/mouse/Action Palette with `--plain`/disabled line
   fallback; docs/contracts/tests/tutorials stay updated with that implementation.
6. **First execution sequence after approval:** use the adjudicated branch `next` (LR1);
   execute T0A-1→T0A-8 (T0A-7 builds the lane entrypoint/validators/CI scaffolds before
   T0A-3/T0A-4/T0A-5/T0A-6; user adjudicates retained non-delegated fields one by one as
   required by LR4); run G0a review/evidence; then T0B-1→T0B-4; run G0b freeze; only then
   start T1A-1. No implementation is claimed until its gate evidence exists.
