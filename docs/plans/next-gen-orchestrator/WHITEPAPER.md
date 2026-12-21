# PolyOrch Next-Generation Workspace Orchestrator

> Whitepaper and adjudication record (English formal edition).
>
> **Status:** proposal and decision record, not an implemented system. Based on the
> 2026-12-18 v0.2 discussion draft; the ten adjudication results at the end are binding
> for this plan. It does not replace `docs/derived/*`, `docs/architecture.md`, or the
> frozen `docs/whitepaper.md` v1.0 record.

| Field | Value |
|---|---|
| Document version | v0.4 (English formal edition, post-adjudication) |
| Date | 2026-12-18 (D65 addendum 2026-12-21) |
| Status | Planning record; user-adjudicated one by one; no next-generation code landed |
| Subject | PolyOrch brand history, project evolution, decision history, session discussion, next-generation workspace orchestrator architecture |
| Historical basis | `docs/whitepaper.md` (frozen v1.0), `docs/architecture.md` (v0.1, 2026-09-20, D16 lens), `.agents/memorys/decisions.md` and `decisions/D0001-D0051.md` (D1-D65), README, git log, ModuKit references in the discussion draft |
| Evidence note | Repository documents and commit history are first-hand. Community practice in this plan comes from live web search on 2026-12-18 and 2026-12-21; full-page versus search-snippet caliber is recorded in the source notes of the adjudication walk. Architecture proposals have not been prototyped |
| Companion documents | [ARCHITECTURE.md](./ARCHITECTURE.md) (target architecture), [DESIGN.md](./DESIGN.md) (contracts and schemas), [PLAN.md](./PLAN.md) (phased implementation plan and open items) |

## 1. Revision Note and Summary

The 2026-12-18 session produced a v0.2 draft that combined three things: PolyOrch's
evolution from September to December 2026, the history of its first two generations, and
a next-generation proposal. This English edition preserves that structure, corrects the
factual snapshot against the repository at write-back time, and records the ten
adjudications made one by one by the user.

PolyOrch has had three generations:

1. **First generation (early September 2026):** vision and frozen v1.0 whitepaper.
   Xmake was the core build engine; delivery was a Lua/Xmake addon; adapters covered
   CMake, Meson, and Colcon; environment and packages came from Pixi, vcpkg, and Conan.
2. **Second generation (late September to November 2026; current repository 0.9.2):**
   CMake helper surface embedded in consumer repositories. It provides Pixi, Rust,
   Node, Python, and native debug faces plus a third-party dependency face. It is used
   by a validation monorepo and ModuKit through a gitlink pin, and produces no standalone
   binary.
3. **Third generation (this plan, decided as a direct replacement):** an independent
   workspace control plane with a Rust core, TOML workspace manifest, native-tool
   adapters, environment/dependency/execution providers, an independent CLI, JSON/UI/AI
   interfaces, artifact provenance, prebuilt distribution, and dual-track development.
   The old CMake helper surface is not carried forward as a compatibility layer.

The core thesis is unchanged: **Poly** means multi-language, multi-platform,
multi-architecture; **Orch** means orchestration. PolyOrch does not replace each
language's native build system; it manages how they are connected, combined, run, and
traced.

## 2. Naming and Brand History

### 2.1 First naming exploration (around 2026-09-18)

Before settling on PolyOrch, the project systematically rejected alternatives:

| Candidate | Meaning | Rejection reason |
|---|---|---|
| ODESYS | Open Dataflow Engineering System | Too broad; Development missing from the acronym |
| DOCA | Dataflow-Oriented Control Architecture | Conflict with NVIDIA DOCA |
| DODA | Dataflow-Oriented Distributed Architecture | Existing small open-source projects |
| DODAS | Dataflow-Oriented Distributed Architecture System | Conflict with CERN DODAS |
| DODDS | Dataflow-Oriented Distributed Development System | Conflict with a US DoD school-system acronym |
| DDSA | Dataflow Distributed System Architecture | Conflict with a chemical substance name |
| Polycon | Polyglot Construction | Same trademark as a building-materials company |
| Polcon | Polyglot Construction | Conflicts in several domains |
| PolyCons | Polyglot Construction | Conflict with an existing polycons framework |
| Foundry, Loom, Anvil, Crucible, Kiln | Generic names | Already used by blockchain, AI, Shopify, build, codegen, and hardware tools |

The strategy then moved from descriptive or generic English words to combined roots,
analogous to `colcon` (collective + construction; read KOL-kon): `PolyOrch` = Polyglot +
Orchestration; read POL-ee-ork, a general multi-language monorepo build orchestrator.

### 2.2 Recorded brand rules

| Scenario | Rule |
|---|---|
| Brand name, titles, logo | `PolyOrch` |
| Repository name | `PolyOrch` |
| CLI command | `polyorch` (Adjudication 1: keep; `porch` rejected) |
| PyPI / npm / crates.io package | `polyorch` |
| Domains | `polyorch.dev` / `polyorch.io` |
| Code import name | `polyorch` |
| Official acronym | **PBOS** |
| English description | `A scalable build orchestrator for polyglot monorepos.` |
| Chinese description | `面向多语言 monorepo 的可扩展构建编排器。` |

The historical naming rule follows the brand-capitalization/command-lowercase convention
of CMake/cmake and OpenCV/opencv.

### 2.3 Session naming discussion and ruling

The session rechecked the names: `polyorch` was reported unoccupied on npm, PyPI, and
crates.io (2026-12-18 probe, not re-verified by this write-back), and GitHub had only a
few same-name repositories including this project. A short command `porch` was
discussed, but `porch` is a generic word and already occupied as an npm/crates.io package
name. **Adjudication 1 chose A: keep `polyorch` as the single command.** No alias is
added; a future alias requires a new ruling. No trademark, domain, Homebrew, or Debian
clearance has been performed.

## 3. First Generation: Frozen Whitepaper and Prototype

### 3.1 Start of the project

PolyOrch started on 2026-09-18. Early decisions included:

- **D1:** port only generic rules, generic skills, and agent configuration from the
  predecessor toolchain; remove domain-specific memory and skills rather than keep copies.
- **D2:** all project artifacts are English; Chinese is limited to AI chat and
  git-excluded plans under `.omo/` (now C4).
- **D4:** configuration that affects build results must be pinned in the repository, not
  left in global user state.
- **D10:** the validation target is a sibling multi-language monorepo containing the
  checkout; its identity lives only in the git-excluded plan zone (C6).

### 3.2 Frozen v1.0 whitepaper

`docs/whitepaper.md` records v1.0 from September 2026 as a frozen historical snapshot.
Its five goals were:

1. Unified build orchestration: one entry point for multi-language monorepos that hides
   heterogeneous native build systems.
2. Adapter architecture: extensible adapters for CMake, Xmake, Meson, Colcon, and future
   tools.
3. Unified environment and dependencies: integrate Pixi for reproducible environments and
   connect vcpkg, Conan, Xrepo, and similar package sources.
4. Native multi-language compilation: Xmake as the native build engine for mixed C++,
   Rust, Python, TypeScript, WASM, and C# projects and cross-language calls.
5. IDE-friendly debugging: generated debug configurations so VS Code and CLion approach
   native C++ breakpoint workflows.

Three non-goals were explicit: do not replace each language's native build system; do not
replace package managers; do not force one build language. The four-layer model was
PolyOrch Core + CLI (orchestration), adapters, the Xmake engine, and Pixi/vcpkg/Conan/Xrepo
(environment and dependencies). The intended flow was:
`polyorch build` -> scan project files into a unified dependency graph -> choose adapter ->
run through Xmake or adapter -> isolate with Pixi -> unified `install/` or `build/` output.

### 3.3 Competitive analysis and open historical claims

The frozen whitepaper compared Bazel, Buck2, Pants, moon, Aster, Guild, and colcon,
emphasizing native Xmake integration, adapters that avoid rewriting projects into one
BUILD language, integrated Pixi/vcpkg/Conan, and cross-language debugging. Later
architecture review recorded open issues: the Guild entry lacked evidence (PIT-2); the
CLion/xmake-idea DAP debugging capability was unverified (O2); package-source pinning
still depended on global tool configuration in violation of invariant 1 (O4). Once
frozen, the whitepaper ceased to be the working authority; `docs/architecture.md`,
`docs/derived/*`, and the decision ledger took over.

## 4. Key Turning Point: D16 CMake-First and the D3 Amendment

This was the most important course correction in PolyOrch's history.

### 4.1 Original D3

Around 2026-09-20, D3 chose Lua code plus an Xmake addon as the v0.1 deliverable, because
the bridges were in `xmake.lua`, a single Lua source could keep the contract in one place,
and Xmake supplied a Lua runtime and addon subsystem.

### 4.2 D16: CMake-first; Xmake reduced to reference and package source

On 2026-09-22, D16 changed the delivery form to a **CMake helper surface** consumed via
`include()` or `add_subdirectory()`. Xmake no longer owned the engine role; it became the
reference corpus and a package-management source (vcpkg/Conan via Xrepo). On 2026-09-23
D3 was amended: the Lua/Xmake-addon delivery form was retired, not deferred, because the
actually shipped code was the CMake helper surface after the full corrosion port and no
Lua product code had shipped. Documentation had to converge on reality.

The correction fixed six design invariants:

1. **Pin everything that affects build results in the repository.** Three historical
   violations existed: engine chosen by a global package manager, IDE resolving the engine
   from PATH, and package-source roots in global configuration.
2. **A bridge discovers, derives, and forwards; it never transcribes configuration.**
   Native manifests are the sole source of configuration truth. D17 clarified that
   staging output artifact bytes into a unified directory is allowed; only configuration
   copying is forbidden.
3. **Single build authority.** Under D16 each native build system is the sole authority
   for its project; generated CMake/VS/Xcode projects are IDE insight projections, never
   a second build path.
4. **Zero intrusion.** Bridged native directories stay clean; PolyOrch writes nothing
   inside them.
5. **Optional missing pieces degrade with a prompt; suspicious toolchain origins fail
   hard.**
6. **PolyOrch does not reimplement engines.** It only owns how tools connect.

These invariants came directly from failures and corrections, and all next-generation
designs inherit them.

### 4.3 Documentation governance

PolyOrch adopted a four-part model early: frozen `whitepaper.md`, living
`architecture.md`, `docs/derived/*` product surface, `docs/modules/*` implementation
reference, plus `.agents/memorys/decisions.md` as the decision ledger. The lesson: a
specification must not outrank reality permanently; when spec and delivery conflict,
either fix implementation or explicitly amend the decision; never keep two truths.

## 5. Second-Generation Implementation History (2026-09 to 2026-11)

The repository reached 238 commits at the v0.2 draft snapshot and 245 commits at this
write-back (HEAD `539fc91`, branch `feat/agent-governance-port`; version in
`CMakeLists.txt` is 0.9.2; zero release tags). Main phases:

- **2026-09-20 to 09-22:** repository and v1.0 whitepaper initialized; single-file Pixi
  CMake helper surface and activation scripts; `cmake -P` case suite, `tests/run.sh`, and
  CTest registration; Rust toolchain helpers, platform/C++ support modules; workspace
  batch import via `cargo metadata` with exact-set regression; `install(TARGETS ... EXPORT)`,
  `find_package` integration, prebuild hooks, multi-config and cross-compile routing;
  corrosion-style Rust helper face with system/pixi dual toolchains, triple families, and
  isolated cargo target directories.
- **2026-09-22 to 10-10:** D23/D24 VS Code debug face settled with `launch.json` as the
  debug surface and shadow buttons retired; language binding triangle for C/C++, Python,
  Node; example naming and fused-tree namespace `polyorch-<dir>`; D29 Node/npm/pnpm
  bridge; D32 Python face with setup/run and debugpy rows; Node/Python debug faces,
  source-mount consistency, TypeScript source maps; D39 embedding sentinel protocol and
  first-wins behavior enabling safe nested `add_subdirectory(PolyOrch)`; D40-D42 EXAMPLE
  and NATIVE debug faces and LIB kind rlib artifacts; D31 retired 58 vendored
  xmake/xrepo skills to the research corpus under `docs/reference/xmake-skills/`.
- **2026-10-14 to 10-26:** `polyorch_option` system; CMP0174 policy guards (a real
  consumer IDE-configuration incident); pnpm workspaces (D43); Rust clean per-package,
  CTest registration, install-surface parity (D44-D46); Node scope strip and bootstrap
  failure IDE hints (D47-D48); execution-truth PATH and LIBCLANG pinning (D49).
- **2026-11-03 to 11-12:** D50 third-party dependency face (version 0.7.3 -> 0.8.0 with
  patches): source acquisition, explicit build verb, manifest identity; package cache
  pack/unpack with relocation gate; command patches, fetch-only recipes, `MAKE_PROGRAM`;
  dependency providers none/system/pixi; vcpkg and Conan lanes; fetch resolution overrides,
  controlled download, online URL. O4 closed on 2026-11-04 with dual-track tool supply:
  Conan via a dedicated Pixi environment and vcpkg-tool built from source by the
  third-party face, with per-library manifest/baseline and sidecar cache identity.
  D51 changed bootstrap tool delivery to an injection contract instead of prepending PATH
  (0.9.1 -> 0.9.2), because prepending Pixi bin leaked gcc to IDEs and made C++ flags
  disappear. Last product commit at the draft snapshot was `d579880` (2026-11-12);
  governance commits followed on 2026-12-18.

Current repository implementation surface: CMake helper modules (Bootstrap, CMake,
ExampleRun, FindRust, Node, Option, Pixi, PlatformSupport, Python, Rust, ThirdParty,
VSCodeDebug, and related); tests (offline cases, fixture e2e, generator matrix);
examples (Pixi, Rust, Node, Python and other multi-language families); docs (frozen
whitepaper, architecture baseline, derived docs, module docs, external profiles, Xmake
reference corpus).

## 6. Consumer Adoption History

### 6.1 Validation monorepo: reference adoption pattern

The early real consumer is the sibling validation monorepo. Its pattern later became
standard: PolyOrch as a git submodule pinned in the consumer; root `CMakeLists.txt` as an
assembly layer calling an ensure helper for sentinel reuse/self-embed; first-wins reuse
when a super-build already added PolyOrch; thin per-language wrapper functions mapping
`USE_PIXI` to `polyorch_rust_setup(FROM pixi|system)`; CMake project version read from
the workspace Cargo manifest with hard-error on mismatch. The consumer treats PolyOrch as
build organization, not a runtime or plugin host.

### 6.2 ModuKit: from scaffold inheritance to formal adoption

ModuKit inherited agent configuration and rule scaffolding from PolyOrch on 2026-10-09.
Four core decisions followed on 2026-10-15:

| Decision | Content |
|---|---|
| D64 | PolyOrch as ModuKit's repository build orchestration layer, adopted immediately at policy level; not involved at runtime |
| D65 | Environment split: mise manages host/agent tools, pixi manages build environments, `pixi.lock` is committed; later B4 moved to pixi single-track and retired mise/rust-toolchain |
| D66 | Root uses the full validation-monorepo-shaped CMake assembly; crates stay pure Cargo; all lanes/examples/install in one graph; IDE files are projections |
| D67 | Submodule gitlink is the only version authority: no `branch=`, no automatic remote tracking, each bump is a separate commit; follow PolyOrch naming grammar and single-version-source discipline; reject PolyOrch's dual C++/cbindgen FFI face and keep one C ABI projection |

ModuKit then registered the PolyOrch submodule (pin `3cbc155`) and followed it through
independent `chore(deps)/chore(submodule): bump PolyOrch ...` commits to the tip
`d579880` (2026-11-12). ModuKit exposed the CMP0174 policy incident (PIT-7), which fixed
six unguarded `cmake_policy` calls in PolyOrch; its gates expanded to Pixi, CMake presets,
and a PolyOrch version floor (0.7.1); M8.5 W1 connected Pixi translation to
`polyorch_rust_setup(FROM pixi)`.

This history proves two things: the CMake helper surface has been used over months in a
real multi-language repository; gitlink pin plus independent bump commits gives strong
reproducibility but creates friction when depending on and iterating on PolyOrch at the
same time (cross-repo changes require submodule bumps, branch coordination, and version
floors). That friction is the real background for the distribution and dual-track
discussion.

## 7. Historical Lessons and Inherited Assets

Inherited assets:

- Six design invariants (pin in repo, discover/derive/forward without transcribing,
  single build authority, zero intrusion, degrade optional/missing and fail hard on
  suspicious toolchains, do not reimplement engines).
- Native tool authority: CMake stays CMake, Cargo stays Cargo; PolyOrch connects.
- Documentation governance: frozen spec + living architecture + decision ledger.
- Tests as gates: CMake cases, fixture e2e, matrix checks.
- First-wins embedding protocol: nested `add_subdirectory(PolyOrch)` is safe.
- Real-consumer-driven fixes: policy guards, stdlib debugging, third-party dependency
  face, bootstrap injection contract.

Historical costs and lessons:

- One major delivery pivot from Lua/Xmake addon to CMake helper surface; specs must face
  reality before being written as fixed routes.
- Frozen whitepapers drift from implementation; living authorities are needed.
- Unverified historical claims: Guild evidence and CLion DAP capability remain open
  (O2, O5; the whitepaper claim cleanup is tracked as an open item).
- No release tags and no standalone binary: the second generation is embedded source, not
  a directly distributable CLI product; this blocks external integration goals.
- Submodule pinning gives reproducibility but high collaboration cost; local source
  override plus dual-track CI is smoother for frequent iteration.
- Single-maintainer risk (bus factor one) requires release governance and contributor
  paths.
- O4 violated invariant 1 for a long time until dual-track supply and a source-built
  vcpkg tool closed it; pinning inputs requires continuous audit.

## 8. Session Discussion Path (2026-12-15 to 2026-12-18)

1. **PolyOrch CMake or Cargo/build.rs?** `build.rs` is a per-crate Rust build script, not
   a cross-language build graph and cannot represent Java, C#, mobile, or frontend
   projects. PolyOrch CMake fits C/C++ and packaging adaptation but must not expand into
   the single build standard for every language. Long-term shape: native tools + thin
   orchestration layer; revisit Bazel/Buck2/Pants only at real scale. Mainstream practice
   is layered composition; keep the boundary replaceable; unified entry, not unified
   engine.
2. **AI-era upper control plane.** Need a unified build entry, CLI, tools, UI views (like
   an IDE CMake view or AI assistant), and cross-language/platform/architecture/artifact
   orchestration integrating Pixi, vcpkg, Conda, and Docker without replacing
   CMake/Cargo/Ninja; comparable to Catkin/Colcon at a higher layer. Category: workspace
   orchestrator / product-grade build control plane. Colcon/Catkin are spiritual relatives
   (package discovery, build-type adapters, topological ordering, isolated builds,
   underlay/overlay) but ROS-bound with weak environment/UI/AI surfaces. Compared colcon,
   Nx/Moon/Turborepo, Bazel/Buck2/Pants, CMake superbuild/PolyOrch, pixi/conda/vcpkg/Conan,
   task runners, and Dagger. Options: keep stacking CMake; migrate to Bazel/Buck2/Pants;
   extend Nx/Moon; build a thin orchestration core. Chosen: thin core, with any
   Nx/Moon-extension evaluation time-boxed. AI-era requirements: schema-first CLI, JSON
   output, plan/explain/doctor, artifact provenance, environment locking; AI is a client,
   not the build-system core.
3. **Product naming.** PolyOrch recommended; CLI `porch` was proposed but rejected in
   Adjudication 1; package/brand remain `polyorch`/PolyOrch; alternatives included
   PolyEnsemble and PolyAxis; avoid narrow or conflicting names such as PolyBuild,
   OmniBuild and UniBuild.
4. **Implementation language, config DSL, plugins, Xmake/Xrepo.** Rust core; TOML static
   primary config with deterministic matrix/template expansion and JSON schema export
   (later D64 #4: named `platform_sets`, no matrix/template expressions);
   v1/v2 have no embedded orchestration/config scripting language; Python 3 is the default
   repository glue-script language with interpreter supplied by the environment provider;
   Lua is used only when a project's own ecosystem already uses Lua; Starlark is deferred
   to backlog as a candidate and Pkl/CUE/Jsonnet/Nix are not adopted (D58). Plugins:
   first-party compiled Rust traits; third-party external processes with versioned
   JSON-RPC over stdio (Adjudication 6); no in-process dynamic-library ABI plugin in v1;
   WASM as a later light-plugin option; plugins never call each other directly and go
   through the core graph model. Xmake/Xrepo: borrow target DSL experience,
   orthogonal rule/task/plugin model, toolchain abstraction, multi-source package access,
   recipe/repo/cache ideas; do not rebuild a full build system, make Lua the primary
   config/runtime, or replace vcpkg/Conan with Xrepo. Xmake is an optional adapter and
   Xrepo an optional provider, consistent with D16.
5. **Integrating into projects.** Default integration is a version-pinned standalone CLI
   binary plus repository config and lockfile, not a Rust library dependency or git
   submodule. Consumers commit `polyorch.toml`, `polyorch.lock`, optional
   `.polyorch-version`, and a thin `tools/polyorch` wrapper. Channels: prebuilt binaries
   with checksum/signature first, then Pixi/conda-forge/Homebrew/Scoop/apt/Docker and
   cargo/npm/PyPI wrappers. Rust crate only as SDK/embedding surface; git submodule only
   for contributors, deep internal integration, or offline vendoring. References:
   Bazelisk + `.bazelversion`, Gradle/Maven Wrapper, vcpkg manifest/submodule, rustup,
   cargo-dist, cargo-binstall, Pixi lockfiles. Long-term value: cut the bootstrap loop
   "install Rust before using the orchestrator"; keep reproducible, auditable,
   replaceable interfaces.
6. **Co-development while depending on PolyOrch.** Two tracks: release mode uses a binary
   pinned by `polyorch.lock`; `--frozen` rejects local overrides, auto-download, and lock
   changes; release CI gates must pass. Dev mode uses local source override with priority:
   CLI flag > environment variable > uncommitted local config > locked release binary.
   Local override never modifies committed manifest/lock; dev artifacts record source
   commit, dirty state, and schema version; release artifacts must not come from dirty
   sources. Cross-repo CI: consumer release track pins release versions; upstream track
   runs PolyOrch main/nightly independently for warning only, not polluting release gates.
   PolyOrch upstream CI maintains representative consumer fixtures and protocol contract
   tests. Rust SDK co-development uses `[patch.crates-io]` or path dependencies and removes
   them before release. Plugin co-development changes external adapter/provider protocol
   first, then backports to core. Two repositories remain default; merge into a monorepo
   only for high-frequency coupling, same-team atomic commits, and unified CI needs.
   Submodule is not the long-term collaboration interface.

## 9. Next-Generation Architecture Definition

### 9.1 Product position

PolyOrch is a workspace build orchestration layer and control plane for
multi-language, multi-platform, multi-architecture projects. It does not compile code,
does not replace CMake/Cargo/Ninja/Gradle/dotnet/pnpm/uv, and does not replace
Pixi/conda/vcpkg/Conan/Docker or package managers. It manages: workspace model and target
graph; native build adapters and environment/dependency/execution providers; platform and
architecture matrices; artifact inventory and origin; unified CLI/JSON/UI/AI interfaces;
quality gates and build orchestration.

**Product form ruling (Adjudication 3):** the independent CLI/Rust core is a direct
replacement, not a compatibility layer over the old CMake helper surface. It lives on a
new branch/line; compatibility shims and sunk-cost carry-over are explicitly rejected.

### 9.2 Inherited and new principles

Inherit the six second-generation invariants, and add:

- Unified entry, not unified engine.
- Unified contract, not unified toolchain.
- Static, parseable configuration first.
- Machine-readable first: JSON schema, structured events, stable diagnostic codes, exit
  codes.
- Adapter process isolation: first-party built in, third-party external.
- Orthogonal environment providers: Pixi/conda manage tool runtimes; vcpkg/Conan manage
  C/C++ dependencies; Docker manages isolation; do not force one package manager.
- Release state and development state separated: release lockfile wins; local override
  serves only local iteration.
- Artifacts are traceable: origin, environment summary, toolchain versions, commands,
  input/output digests, and PolyOrch origin.
- Do not rebuild infrastructure: add cache, remote execution, sandboxes, and package
  registries only when real scale demands them.
- **Config boundary ruling (Adjudication 4):** `polyorch.toml` declares orchestration and
  connection facts only; build semantics stay in native manifests, which remain the sole
  configuration truth.

### 9.3 Layered architecture

```
+--------------------------------------------------------------+
| Client layer                                                 |
| Human CLI / TUI / VS Code project graph / Web panel / AI / MCP|
+--------------------------------------------------------------+
| PolyOrch workspace orchestration core                        |
| manifest parse / workspace model / target graph / planner /  |
| scheduler / platform matrix / affected analysis / tasks and  |
| gates / event stream / structured diagnostics / JSON schema / |
| plan / dry-run / explain / doctor                            |
+-----------------------------+--------------------------------+
| Native build adapters       | Environment and tool providers  |
| cargo / cmake / ninja       | pixi / conda / vcpkg / conan    |
| gradle / dotnet / pnpm      | docker / devcontainer / SDK     |
| uv / xmake / custom         | cross-compile toolchains        |
+-----------------------------+--------------------------------+
| Artifact and provenance layer                               |
| artifact inventory / hashes / env summary / test and gate    |
| results / provenance                                        |
+--------------------------------------------------------------+
| Native language manifests and lockfiles remain sole truth   |
| Cargo.toml / CMakePresets / pyproject / package.json / ...   |
+--------------------------------------------------------------+
```

### 9.4 Configuration surface: `polyorch.toml`

Historical pre-D64 sketch (non-v1; kept for context only — provider lists, `[matrix.*]`,
and the node adapter are not valid v1 closed schema; see DESIGN §3.2):

```toml
[workspace]
name = "acme"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[targets.cpp_core]
adapter = "cmake"
manifest = "native/CMakePresets.json"
preset = "release"
deps = "cpp"
platforms = ["linux-x64"]

[targets.host]
adapter = "cargo"
manifest = "crates/host/Cargo.toml"
needs = ["target:cpp_core"]

[targets.web]
adapter = "node"
manifest = "web/package.json"

[env.dev]
providers = ["pixi"]

[deps.cpp]
providers = ["vcpkg"]

[exec.host]
provider = "host"

[matrix.default]
platforms = ["linux-x64"]

[tasks.copy_web_assets]
kind = "copy"
from = ["web/dist/"]
to = "out/www/"
needs = ["target:web#build"]

[tasks.gen_bindings]
kind = "exec"
script = "tools/gen_bindings.js"
runtime = "js"
env = "dev"
inputs = ["idl/"]
outputs = ["generated/"]
needs = ["target:cpp_core#build"]
```

This sketch is illustrative across phases; v1 implements Cargo/CMake/process adapters,
Pixi/`system` environment, host execution, built-in copy/link operations, and embedded
QuickJS JS task scripts (D62/S1). Rules: TOML statically declares targets and named
provider bindings (explicit on target/task or via `[defaults]`), canonical platform IDs
plus optional structured prerequisites beside the ID (D62/S4), and typed `needs` refs
(`target:`/`target:#verb`/`task:`/`artifact:`); deterministic matrix/template expansion
with no condition/interpolation evaluator and no auto-inferred cross-target edges
(D62/S6; matrix/template superseded by D64 #4 named `platform_sets`); export `polyorch.schema.json`; dynamic discovery is adapter-probe JSON, cached
and auditable; config remains data (embedded JS is for explicit task scripts, not config
evaluation); `polyorch.lock` records resolution/plan (adapter/provider versions, graph
digest, native lock paths/digests, environment snapshot, tool paths/versions, artifact
plan) and no artifact content digests or second package lock; canonical digests use RFC
8785 JCS semantics; comparison is reformat-invariant. Under Adjudication 4, no compiler
flags, dependency versions, or test parameters may move into this file. Exact schemas,
bindings/ref grammar, task security rules and locked/frozen semantics are in
[DESIGN.md](./DESIGN.md).

### 9.5 Adapters, providers, and extension architecture

**Adjudication 9 + D57 refinement:** four orthogonal extension faces (the D56 shorthand
"three axes" is superseded by making the environment/toolchain face explicit);
first-party capabilities are built into the Rust core behind traits; third-party
extensions use the external process protocol:

- **BuildAdapter:** `probe / plan / build / test / pack / clean / graph / artifacts`.
  CMake adapter covers C/C++ project discovery, tests, install surface, compile database,
  and C/C++ language metadata. C/C++ is not a separate plugin.
- **Toolchain/EnvironmentProvider:** Pixi, system, conda, Android SDK/NDK, Xcode/MSVC,
  cross-compile toolchains; supplies tools and runtimes while keeping PATH injection
  explicit.
- **DependencyProvider:** vcpkg and Conan keep their native manifests/lockfiles
  (`vcpkg.json` + baseline/overrides; `conan.lock` + profiles) as sole truth; PolyOrch
  discovers, resolves, locks identity, and exposes package paths/tools without rewriting
  dependency resolution.
- **ExecutionProvider:** Docker/Podman/host wrap where commands run; orthogonal to where
  toolchains come from (environment provider) and where libraries come from (dependency
  provider). Container image packaging is a separate target/artifact, not the same thing
  as executing commands in a container.
- Third-party external processes use **JSON-RPC 2.0 over stdio** (`initialize` negotiates
  protocol version and capabilities; `probe` returns tools/env/schema; `plan` returns
  command plans and expected artifacts; `run` streams structured events; `graph` returns
  visible targets/artifacts; plus doctor/clean/explain by capability). Adjudication 6
  selected newline-delimited JSON-RPC 2.0 over stdio; DAP, LSP, BSP, BEP, and MCP are
  reference interaction models only, not copied envelopes.

Xmake/Xrepo boundary: borrow their separation of rules, tasks, packages, repositories,
and multi-source integration; keep Lua out of the core config/runtime; keep Xrepo as an
optional future DependencyProvider, not a replacement package registry and not the core.

### 9.6 CLI, JSON, UI, and AI

Command surface:

```
polyorch graph --json
polyorch list --json
polyorch describe <target> --json
polyorch plan <task>
polyorch build <target>
polyorch test <target>
polyorch pack
polyorch run
polyorch doctor
polyorch env show <target>
polyorch artifacts
polyorch explain <target>
polyorch schema --json
```

Requirements: stable JSON on stdout, diagnostics on stderr, logs to files; stable exit
and diagnostic codes; schema/capability discovery; MCP server is a thin adapter of the
same API, not separate logic; UI is not tied to a VS Code CMake view; core exposes graph
and events, and VS Code/TUI/Web are thin clients; CMake File API,
compile_commands.json, cargo metadata, and Gradle Tooling API are converted by adapters
into the unified graph model; VS Code integration calls CLI/JSON rather than
implementing DAP.

### 9.7 Ecosystem integration map and coupling rules (D57, adopted 2026-12-18)

Languages are target metadata, not extension points. Every target has one primary
BuildAdapter; cross-language composition uses artifact edges (for example a CMake
library artifact consumed by a Python/Rust packaging target, or a server binary consumed
by an OCI image target). The core only sees uniform target, edge, task, artifact, and
environment objects.

Two dependency patterns coexist:

- **Coupled ecosystem suites:** the native tool owns its own resolution and lockfile
  (Cargo/Cargo.lock, dotnet/NuGet, pnpm/npm workspaces, Flutter/pub, Gradle/Maven,
  Python PEP 517 frontends). The ecosystem adapter reports dependency edges and lockfile
  identity; do not force these through an external DependencyProvider.
- **Orthogonal providers:** CMake does not resolve C/C++ packages (vcpkg/Conan do);
  Pixi/system supply toolchains and runtimes; rosdep/conda/system supply system packages;
  Docker/Podman supply execution isolation.

| Ecosystem / scenario | BuildAdapter | Toolchain / EnvironmentProvider | DependencyProvider | Execution / notes |
|---|---|---|---|---|
| C/C++ (Linux/macOS/Windows/cross) | `cmake` (later Meson/Ninja/xmake); CMake File API, presets, compile_commands | Pixi, system, MSVC, Apple clang, Android NDK, cross toolchains | vcpkg, Conan, system (optional xrepo) | host / Docker / Podman; CMake remains build authority |
| Rust | `cargo` via cargo metadata; build/test/pack/install | Pixi rust / rustup / system; cross triples via toolchain provider | Cargo owns Cargo.toml/Cargo.lock; native C libs may use vcpkg/Conan | host/container; rlib/cdylib/bin; artifact edges to Python/Node packaging |
| Python | Python project adapter following PEP 517/518 and pyproject.toml; uv or build backend (setuptools, hatchling, maturin); do not hardcode pip | Pixi, uv venv, system, conda | pyproject + uv.lock/Poetry/pip-tools; Pixi/conda external sources | host/container; wheel/sdist; native extensions link via artifact edges |
| C# / .NET | `dotnet` adapter (sln/csproj build/test/pack) | Pixi dotnet SDK / system | NuGet resolved natively (packages.lock.json + NuGet.config) | host/container; RID/platform matrix |
| TS / JS frontend/backend | `node`/`pnpm` workspace adapter reading workspaces and native scripts/tsc/Vite/Next | Pixi node/pnpm / system | ecosystem package manager owns lockfile; never copy versions into polyorch.toml | host/container; dist/bundles/SSR services |
| Flutter / Dart | `flutter`/`dart` adapter (pub get, build apk/ipa/web/desktop) | Pixi/system + Android SDK/NDK + Xcode (iOS/macOS targets need macOS host) | pub owns pubspec.yaml + pubspec.lock | device/emulator execution provider; never reimplement Flutter build |
| Lua | `luarocks` adapter when rockspec exists; process adapter or host project otherwise; do not invent a universal Lua builder | Pixi/system | LuaRocks / system | usually embedded in a C/C++/xmake host target |
| Android | `gradle` adapter (Android Gradle Plugin; Gradle Tooling API) | Pixi/system + Android SDK/NDK | Gradle/Maven native resolution; NDK C++ deps may use vcpkg/Conan | adb/emulator/device execution; Linux/macOS hosts common |
| iOS / macOS | `xcodebuild` adapter or SwiftPM adapter | Xcode/Apple SDK/system (macOS host required) | SwiftPM/CocoaPods native locks | signing/provisioning may become SigningProvider; plan-only on non-macOS hosts |
| ROS / ROS 2 | `colcon` adapter (package.xml, ament_cmake/ament_python/cmake, colcon list/graph/build/test) | System/Pixi/RoboStack or container image; rosdep provider | rosdep / conda(RoboStack) / system / private apt | underlay/overlay mapped to environment layers; Linux primary; wrap Colcon, do not rewrite it |
| Docker / Podman | container packaging target only; not a compiler | runtime/image digest in environment snapshot | — | shared ExecutionProvider trait for host/container/image; handle mounts, UID, rootless, platform flags, digest lock |
| Web/service mixed repos | Node + backend + container targets | composed per target | each native ecosystem lock | cross-language artifact edges, parallel tasks, gates, provenance |

**Lock semantics.** `polyorch.lock` records orchestration-level resolution: selected
adapter/provider versions, platform matrix expansion, target graph digest, paths and
content hashes of native lockfiles, environment snapshots (for example image digest or
Pixi lock digest), and artifact plan. It must not copy every package version into a
second package lock. Providers without a native lock must emit a verifiable snapshot
digest or be marked `non-hermetic` so `--frozen` stays honest.

**Platform model.** Canonical platform IDs are `os-arch` short names; libc/ABI/runtime
minimums are optional structured prerequisites beside the ID (D62/S4), not part of it.
Targets declare `platforms` and `requires_host` (for example iOS/macOS build needs a
macOS host). Matrix expansion is static; runtime capability checks produce explicit skip
or failure, never a silent green. Phase 2c/3 validates structured prerequisites
(glibc/libstdc++/libc/kernel/distro/macOS/MSVC) before execution/import with stable
PLATFORM diagnostics; release metadata records measured glibc/libstdc++ baselines with
old-glibc smoke tests (no glibc bundling; no unverified arch claims).

**Config and escalation.** Native tasks are preferred (`cargo test`, `dotnet test`,
package scripts, CMake targets, `colcon test`). When a native task does not exist,
`polyorch.toml` declares an explicit task with `inputs`, `outputs`, `platforms`, and
`needs`; multi-line shell logic must not be embedded in TOML. Config stays static data
(no conditions/interpolation; no manifest auto-inferred cross-target edges; D62/S6). v1
uses a single embedded QuickJS JS script stack (`runtime = "js"`; D62/S1) with a
same-binary isolated runner, workspace-confined host fs bindings, and built-in `copy`/
`link` operations exposed uniformly as TOML tasks, leaf CLI commands, and generated JS
host bindings; no external Python/Node/Lua orchestration runtime or duplicate script
libraries; JS host bindings expose no arbitrary shell/child-process API in v1; packaging
and compiler link steps stay with native tools/adapters. Starlark remains backlog-only for
future config macros and is reconsidered only if a real repeated config-macro need appears;
Pkl/CUE/Jsonnet/Nix are not adopted. Boa is rejected. Dynamic discovery remains in
adapter `probe/graph` JSON.

### 9.8 Script runtime dependency policy (D58, adopted 2026-12-18)

Interpreters and script runtimes are part of the environment, never part of the PolyOrch
distribution:

- **Default resolution:** tasks declare a runtime name (for example `runtime = "python"`);
  the active Toolchain/EnvironmentProvider resolves the exact interpreter path/version.
  v1 uses Pixi; later providers follow the same contract.
- **Explicit system fallback:** `provider = "system"` may be selected explicitly, but is
  marked `non-hermetic` in the lock/provenance and never used as a silent default.
- **Container path:** Docker/Podman execution may supply the interpreter inside a
  digest-pinned image (optional execution provider, not a v1 dependency).
- **Rejected:** bundling a Python/Lua/Node runtime into the PolyOrch binary or release
  bundle; vendoring interpreter binaries inside repositories as a general mechanism.
- **Lock and locked/frozen behavior (D60/A1):** `polyorch.lock` records interpreter
  version, provider identity, environment snapshot/image digest, and artifact plan (no
  artifact content digests). Default may update lock/materialize env; `--locked` never
  modifies the lock but may materialize missing locked environments; `--frozen` means
  locked + no network/downloads/installs/environment writes + hermetic only [historical
  D60 wording; superseded by D64 #2: `--frozen` adds no PolyOrch network/download/install/
  environment/lock writes and host execution is never claimed OS-hermetic]; missing
  interpreter/tool/environment or non-hermetic state is a hard failure (optional task may
  SKIP by explicit capability rule, exit 3), never a silent switch to a system binary;
  dev overrides are rejected under both locked and frozen.
- **Tooling:** provider executables (`pixi`, `uv`, `cmake`, `cargo`, `docker`, `podman`)
  are also discovered/pinned or reported missing with a fix hint; they are not bundled
  into the PolyOrch CLI. Scripts declare `inputs`, `outputs`, and `platforms` in their
  task; third-party script dependencies come from the project environment manifest or
  PEP 723 inline metadata with a lockfile (`uv lock --script`), never global installs.
- Only tasks that use scripts need an interpreter; a workspace without scripts needs no
  Python/Lua runtime. The PolyOrch core remains a single Rust binary.

**Superseded in part by D62/S1 (2026-12-21):** the external env-provided interpreter
model above no longer applies to PolyOrch orchestration scripts. The user objected that
external interpreters can be broken by the host environment and are unavailable offline
or on immediate install; the adopted replacement is an embedded, pinned, statically
linked QuickJS engine as the single v1 JS script stack (with isolated same-binary runner,
operation registry, and workspace-confined JS host bindings). Native build toolchains and
project dependencies are still environment-provided; no external script interpreter is
bundled or required for orchestration scripts. Boa is rejected; Starlark remains backlog.

## 10. Distribution, Integration, and Dual-Track Co-Development

### 10.1 Release and dev state

```
PolyOrch source repo (crates/ adapters/ providers/ fixtures/ integration tests)
        | local checkout                 | release build + signing
        v                                v
consumer repo                      prebuilt polyorch vX.Y.Z
polyorch.toml / polyorch.lock      checksum (signing later)
.polyorch-version / tools/polyorch
.polyorch.local.toml (uncommitted)
        |
        v
launcher/wrapper: CLI --source > POLYORCH_DEV_SOURCE (env) > local uncommitted override > locked release
  dev mode: local build, provenance marks commit/dirty; frozen mode: rejects override/download/lock writes
        |
        v
PolyOrch core execution -> cargo/cmake/ninja/... -> artifacts + provenance (release/dev marker)
```

(Environment variable names follow the chosen `polyorch` CLI spelling.)

### 10.2 Cross-repo CI dual track

PolyOrch PR/main runs unit tests, protocol contract tests, representative consumer
fixtures, release build + signing. Release track of consumer CI locks a release version
with `--frozen` and must pass; upstream track runs PolyOrch main/nightly independently as
a warning and does not pollute release gates.

### 10.3 Local co-development flow

Modify PolyOrch source -> build local binary -> consumer runs local dev link -> creates
uncommitted `.polyorch.local.toml` without touching manifest/lock -> `dev status` shows
path/commit/dirty/schema -> daily commands use local binary and artifacts carry dev
provenance -> when stable, `dev unlink` -> release PolyOrch -> update `polyorch.lock` ->
release regression.

## 11. Roadmap and Compatibility Migration

The existing PolyOrch is not abandoned; it is superseded as the delivery form under
Adjudication 3. The new implementation is built on a new branch with no compatibility
layer.

- **Phase 0: foundation and boundaries.** Confirm new branch/repository topology; add
  MIT OR Apache-2.0 license files and workspace metadata; define semver, tag, changelog,
  checksum, and release workflow; create Rust workspace skeleton and frozen draft JSON
  schemas; correct historical claims (O2/O5) and stale status items (O4 closure).
  Detailed tasks and acceptance are in [PLAN.md](./PLAN.md).
- **Phase 1: minimal vertical slice (v0.1.0, Linux x64 + Pixi).** Rust CLI (`polyorch`);
  TOML manifest/schema with connection facts only; target graph, plan/doctor/list/describe
  JSON; built-in Cargo, CMake, and process adapters (CMake covers C/C++ discovery and
  compile database); built-in Pixi environment provider; minimal task model (`native`
  alias, built-in `copy`/filesystem `link`, `exec` command array or embedded QuickJS JS
  script via single operation registry with leaf CLI/JS host bindings and isolated
  runner; D62/S1); `polyorch.lock` and `--frozen`; prebuilt Linux x64 binary on GitHub
  Releases with SHA-256 checksums, `.polyorch-version`, wrapper, measured Linux
  compatibility baseline metadata, and first tag `v0.1.0`; minimal provenance
  (source/dirty marker, env snapshot, artifact digests, structured platform
  prerequisites); representative fixture. Per Adjudications 5/8 and D62, first release
  targets Linux x64 only and Pixi only; other languages, providers, platforms, plugin
  protocol, UI, cache, Bundle/CAS, affected analysis, remote execution, and SBOM wait.
- **Phase 2: multi-language, multi-environment, external protocol, platforms.** External
  process JSON-RPC 2.0 stdio protocol with version negotiation/capability discovery/
  cancellation/event streams/contract fixtures; Docker/Podman execution provider; vcpkg
  and Conan dependency providers on the same built-in extension architecture; conda
  provider; artifact inventory/provenance expansion and structured platform prerequisite
  probe/validation in Phase 2c; MCP API adapter first and TUI thin client after machine
  contract stability (Web deferred; clients never own subprocesses/credentials); cross-repo
  CI dual-track templates; signing/attestation and package channels; Python/Node/dotnet/
  Gradle/Flutter/Colcon adapters prioritized by real fixtures; Linux-arm64/macOS/Windows
  CI matrix expansion only after verification (O6 hold: Windows out of v0.1).
- **Phase 3: ecosystem and scale (on real demand).** WASM light plugins; cache, affected
  analysis, remote execution only on demand; Bundle/CAS and future CacheBackend/BundleStore
  extension faces only on measured cross-machine/offline demand with separate manifest/
  trust/license/prerequisite/GC design (never in `polyorch.lock`); offline mirrors, SBOM,
  release provenance; plugin discovery only on demand; Starlark/Pkl/CUE evaluation only
  if backlog trigger; evaluate Bazel/Buck2 selectively at scale, never wholesale
  replacement; keep consumer chains stable; migrate remaining embedded-CMake consumers to
  CLI-based workflow only after the new core is proven. Note: Adjudication 3
  rejects a compatibility layer for the old CMake surface as a first-class product; any
  adapter work is new-contract work, not legacy-compat glue.

**D60 panel-review refinements (2026-12-18):** after the expert-panel review the eight
adjudicated refinements now bind Phase 1/2: locked vs frozen two-mode semantics (A1);
lock content boundary + RFC 8785 JCS canonical digests with artifact output digests in
provenance (A2); explicit `env`/`deps`/`exec` bindings or `[defaults]`, canonical
platform table and typed `needs` refs (A3); strict task/script security with confined
copy, clean env, `pass_env`/`secrets` allowlists, redaction and release guard (A4);
host-first tool discovery with explicit `polyorch tool install` deferred to Phase 2 (A5);
v1 integrity-only SHA-256 wording, Phase 2 attestations/signing, exact
`.polyorch-version`, wrapper cache/offline rules, `.polyorch.local.toml` precedence,
semver `polyorch` requirement and exact `schema` (A6); protocol spec frozen as Phase 2
entry gate with explicit cancellation/no-batch/no-reverse/limits/timeouts/crash/error
rules (A7); v1 sequential deterministic scheduler with fixed query single-JSON, execution
NDJSON, diagnostics and exit codes 0-3, Phase 2 opt-in `--jobs N` (B8). Full details and
C2 evidence notes are in [DESIGN.md](./DESIGN.md), [ARCHITECTURE.md](./ARCHITECTURE.md),
and [PLAN.md](./PLAN.md).

**D61 remaining open-item refinements (2026-12-18):** R1 same-repo long-lived branch
(working name `next`) preserving history/governance but removing old product tree on the
new branch, old line maintenance-only, v0.1.0 cutover/archival with manual migration guide
and no compatibility layer; R2 narrow managed tool store (`pixi`, optional `uv`) with
built-in pinned version/platform URL+SHA-256 catalog, explicit `tool install` only,
matching-digest mirrors, atomic locked cache, lock tool source/path/digest, frozen
verify-only; R3 GitHub Immutable Releases + Artifact Attestations primary for Phase 2 with
optional wrapper verification, cosign/minisign only on non-GitHub/offline need, and
demand-ordered channels each with documented credential ownership/rollback; R4 Phase 2
bounded deterministic `--jobs N` scheduler with declared-output overlap serialization/
exclusive tasks, fail-fast cancellation/`--keep-going`, isolated logs/NDJSON and
`supports_job_hint`; R5 immutable namespaced diagnostic codes + `schemas/diagnostics.json`
registry gate and four independent integer schema versions with additive-only same-major
evolution/explicit migration/dual-emit; R6 ordered Phase 2 waves (2a core/trust, 2b
adapters by real fixture order, 2c platforms by CI evidence) and measured triggers for all
Phase 3 work plus a 100/1k/10k-target benchmark harness before performance targets. See
§13.3, [DESIGN.md](./DESIGN.md), and [PLAN.md](./PLAN.md).

## 12. Key Risks and Open Items

- **Product boundary risk:** drifting into reinventing build systems, package managers,
  or remote cache platforms. Hold the orchestration-layer boundary.
- **Dual-form risk:** old CMake helper surface vs new CLI. Adjudication 3 resolves it by
  direct replacement on a new branch; old docs must not present both as first-class
  forward paths.
- **Local override leakage:** dirty source builds must be blocked from release by
  `--frozen` and provenance gates from day one.
- **Plugin governance:** protocol versioning, permissions, error codes, contract tests,
  and security boundaries remain to be specified; JSON-RPC 2.0 stdio is only the transport
  and message skeleton.
- **Supply-chain and release governance:** first tag, release signing/checksum, SBOM,
  multi-channel distribution, and contributor path are needed for bus-factor mitigation.
- **Historical claims cleanup:** O2/O5 (Guild evidence, CLion DAP assertion) still open
  in `.agents/memorys/status.md`.
- **License governance:** Adjudication 10 chose MIT OR Apache-2.0; new branch should add
  `LICENSE-APACHE` and `LICENSE-MIT` and `Cargo.toml` SPDX expression; do not relicense
  third-party code without permission.
- **Evidence caliber:** community comparisons in the walk are from 2026-12-18 live web
  search (mostly search-returned page bodies; some full-page fetches); no cross-platform
  prototype exists. TOML expressiveness, external protocol, prebuilt distribution, and
  dual-track CI need MVP spikes.
- **Platform matrix:** Linux x64 only in v1; Windows/macOS/cross-compile validation not
  performed.
- **Deferred original draft questions:** the session deferred adopting any external P2
  pattern; next-generation MVP spike work is not started.
- **Open timing question from Adjudication 9:** vcpkg/Conan/Docker are on the same
  built-in extension architecture; their delivery is v2 unless explicitly pulled into v1
  (which would reopen the Adjudications 5/8 scope).
- **Starlark/scripting:** D62/S1 supersedes the script-runtime parts of D58: v1 uses an
  embedded pinned QuickJS JS script stack (single operation registry with built-in
  `copy`/`link`, leaf CLI, generated JS host API; isolated same-binary runner with limits;
  no external Python/Node/Lua orchestration runtime, no Boa). Starlark remains backlog-only
  for future config macros; repeated macro demand triggers a new ruling (see
  [PLAN.md](./PLAN.md) open items).
- **Panel-review resolutions (D60):** locked/frozen split, lock content/JCS canonicalization,
  explicit bindings/platform table/typed refs, task security/environment/secrets rules,
  provider-tool discovery, release/version/wrapper rules, protocol freeze gate, and
  sequential v1 scheduler/CLI contract are recorded; remaining open items are maintained in
  [PLAN.md](./PLAN.md) §9. C2 external-source notes live in [DESIGN.md](./DESIGN.md) §11.
- **Remaining-open-item resolutions (D61):** branch topology (`next` branch; old line
  maintenance-only), narrow managed tool store, attestation-first release trust/channel
  order, bounded deterministic parallel scheduler, immutable diagnostic-code registry and
  additive schema evolution, Phase 2 ordered waves and measured Phase 3 triggers are
  recorded in §13.3; concrete branch name/catalog contents/benchmark numbers remain tracked
  in [PLAN.md](./PLAN.md) §9.
- **Second-round resolutions (D62):** embedded QuickJS single JS script stack + single
  built-in operation registry (copy/link + leaf CLI + JS host API, isolated runner);
  Bundle/CAS/cache still Phase 3 triggers; CLI/JSON/events first with TUI/MCP/IDE order;
  canonical platform IDs + structured prerequisites and Linux binary compatibility model;
  explicit toolchain binding/host-first/narrow managed store; explicit typed `needs` and
  static TOML schema with no auto-inferred cross-target edges or TOML condition
  interpolation. Details in §13.4 and [DESIGN.md](./DESIGN.md) §3/§4/§9; remaining open
  details tracked in [PLAN.md](./PLAN.md) §9.

## 13. Adjudication Record (2026-12-18, user-adjudicated one by one)

| # | Decision | Ruling | Key note |
|---|---|---|---|
| 1 | CLI name | A | Keep `polyorch`; no `porch` |
| 2 | Whitepaper placement | B | Full English formal document under `docs/plans/next-gen-orchestrator/` |
| 3 | Product form | Direct replacement | Independent CLI/Rust core replaces CMake helper surface; new branch; no compatibility layer or sunk-cost carry-over |
| 4 | TOML boundary | A | Orchestration/connection facts only; native manifests remain sole config truth |
| 5 | MVP scope | A | End-to-end vertical slice; Cargo/CMake/custom + Pixi; lock + frozen + prebuilt checksum release; minimal provenance; everything else deferred |
| 6 | External protocol | A | JSON-RPC 2.0 over stdio (newline-delimited); DAP/LSP/BSP/BEP/MCP reference only |
| 7 | Release/distribution | A | Prebuilt binaries on GitHub Releases + SHA-256 + version-pin/wrapper; first tag v0.1.0; signing/channels later |
| 8 | Platform/provider scope | A | Linux x64 + Pixi only in v1 |
| 9 | C/C++/CMake/vcpkg/Conan/Docker architecture | A | Four orthogonal extension faces after D57 (BuildAdapter, Toolchain/EnvironmentProvider, DependencyProvider, ExecutionProvider); first-party Rust traits built in; third-party JSON-RPC; borrow xmake/xrepo layering, not xmake/xrepo core. CMake/C++ in v1; vcpkg/Conan/Docker same architecture, timing per scope. (The original "three axes" shorthand is superseded by D57/D60) |
| 10 | License | B | MIT OR Apache-2.0 dual license for the new implementation |

### 13.1 Adopted architecture refinement (D57, 2026-12-18)

After the adjudication walk, the user adopted the proposed ecosystem integration
refinement: four explicit orthogonal extension faces (BuildAdapter,
Toolchain/EnvironmentProvider, DependencyProvider, ExecutionProvider); coupled native
ecosystem suites versus orthogonal providers; one primary adapter per target with
artifact-edge composition; orchestration-level lock semantics referencing native
lockfile digests; platform/host capability rules; Colcon wrapped rather than reimplemented;
Docker/Podman as execution provider plus separate container packaging target; TOML only
declaring connection/orchestration facts with external script references for glue; v1
with no embedded orchestration scripting. Starlark was later moved to backlog and is not
scheduled for v2 (D58). Details are in section 9.7.

The user later selected **A** in the interpreter dependency option set and the plan was
refined by D58: script interpreters are resolved by the Toolchain/EnvironmentProvider
(Pixi in v1), with explicit `system` fallback marked non-hermetic, optional container
runtime later, no bundled or repository-vendored interpreter; Python 3 is the default
script language, Lua only when the project ecosystem already uses it, and Starlark is
deferred to backlog rather than scheduled for v2. Details are in section 9.8.

### 13.2 Expert-panel review adjudications (D60, 2026-12-18, user-adjudicated one by one)

| # | Decision | Ruling | Key note |
|---|---|---|---|
| 1 | Locked/frozen modes | A | `--locked`: lock immutable, locked provisioning allowed; `--frozen`: locked + no network/downloads/install/writes + hermetic only (historical D60; superseded by D64 #2: host v1 never claimed OS-hermetic); dev overrides rejected in both |
| 2 | Lock content/canonicalization | A | Lock = resolution/plan only; artifact output digests in provenance/artifacts; RFC 8785 JCS canonical digests; reformat-invariant comparison |
| 3 | Config bindings/platforms/refs | A | Explicit `env`/`deps`/`exec` bindings or `[defaults]`; canonical platform mapping table; typed `needs` refs with cycle detection |
| 4 | Task/script security | A | Confined copy rules; no shell/`$` expansion; default clean env; `pass_env`/`secrets` allowlists + redaction; fixed precedence; release guard |
| 5 | Provider tool bootstrap | A | Host PATH discovery in v1; explicit `polyorch tool install` managed store Phase 2; nothing bundled; frozen hermetic/preinstalled only (historical D60; superseded by D64 #2: frozen requires locked/verified state, host not OS-hermetic; system/non-hermetic rejected); locked marks non-hermetic |
| 6 | Release/version contract | A | v1 SHA-256 integrity only (not authentication); Phase 2 attestations/signing; `.polyorch-version` exact; wrapper cache/atomic/offline; `.polyorch.local.toml` precedence; semver `polyorch` + exact `schema` |
| 7 | External protocol | A | Phase 1 internal seam + fixtures; Phase 2 entry gate protocol spec freeze with explicit cancellation/no batch/no reverse/limits/timeouts/crash/seq/backpressure/error rules |
| 8 | Scheduler/CLI contract | B | v1 sequential deterministic topological execution (native parallelism preserved); Phase 2 opt-in `--jobs N`; query single JSON, execution NDJSON, diagnostic object, exit codes 0-3, dry-run/ordering |

### 13.3 Remaining open-item adjudications (D61, 2026-12-18, user-adjudicated one by one)

| # | Decision | Ruling | Key note |
|---|---|---|---|
| R1 | Branch/repository topology | A | Same repo long-lived branch (working name `next`); keep history/governance, remove old product tree on new branch; old line maintenance-only; v0.1.0 switch/archive + manual migration guide; no compat layer |
| R2 | Managed tool store | A | Narrow catalog `pixi`/optional `uv`; built-in pinned version/platform URL+SHA-256; explicit `tool install <name>@<version>` only; mirror must match digest; atomic locked cache + list/verify/remove; lock tool source/path/digest (incl. host exec digest); frozen verify-only |
| R3 | Release trust & channels | A | GitHub Immutable Releases + Artifact Attestations primary (SLSA Build L2, offline verify); wrapper optional verify/print command; cosign/minisign only on non-GitHub/offline need; channels v1 Releases → 2a attestations + optional Docker digest → 2b one at a time on demand with owner/credentials/rollback |
| R4 | Phase 2 parallel scheduler | A | Bounded deterministic `--jobs N` (default 1); topo+lexicographic queue, global seq; output overlap/nesting serialized + `exclusive`; fail-fast sibling cancel/process-tree cleanup, `--keep-going`; isolated per-task logs/NDJSON; `supports_job_hint`; unchanged event/exit schema |
| R5 | Diagnostics & schema evolution | A | Immutable `POLYORCH_<AREA>_<SLUG>` codes + `schemas/diagnostics.json` registry gate; message mutable/code stable; four independent integer schema versions; same-major additive-only/unknown-tolerant; breaking major + migration/dual-emit; explicit migrate |
| R6 | Phase 2 priority & Phase 3 triggers | A | Phase 2 waves 2a core/trust, 2b fixtures-ordered adapters, 2c CI-verified platforms; Phase 3 triggers measured (cache/affected/remote/WASM/mirrors/SBOM/Starlark/Bazel eval); 100/1k/10k-target benchmark harness before performance targets |

### 13.4 Second-round adjudications (D62, 2026-12-21, user-adjudicated one by one)

Reviewed another-AI consolidated outline against D56-D61; S1 was revised during the walk
after the user rejected external interpreters for instability/environment dependence/
offline-distribution concerns.

| # | Decision | Ruling | Key note |
|---|---|---|---|
| S1 | Script stack and atomic operations | A (revised: embedded QuickJS) | Single JS stack: vendored/static QuickJS in PolyOrch binary, same-binary isolated runner + limits; JS/ES modules (`runtime = "js"`); no external Python/Node/Lua orchestration runtime, no Boa; built-in `copy` + filesystem `link`; one Rust operation registry exposed as TOML task, leaf CLI (`polyorch fs copy` / `polyorch fs link`), generated JS host bindings (`polyorch.fs.*` + `.d.ts`); no duplicate script libraries; host API workspace-confined fs/task context only, no arbitrary shell/child-process binding; packaging/compiler link delegated to native tools/graph tasks; script engine version/script digest/env/input/output in provenance; `--frozen` needs no interpreter download |
| S2 | Bundle/CAS/cache scope | A | No task cache/CAS/Bundle/CacheBackend/BundleStore in v1; Bundle+CAS Phase 3 candidates with measured triggers + new ruling; lock never stores output digests; separate schema/trust/attestation/platform-prereq/license/GC design; no R2/R3 bypass |
| S3 | TUI/Web/IDE/MCP clients | A | v1 CLI + single-JSON queries + NDJSON events/diagnostics/exit codes only; TUI Phase 2 thin client after contract stability (only existing features), MCP before dedicated IDE plugin, IDE thin CLI/JSON adapter (no DAP), Web deferred (future loopback/read-only + token for writes); clients never own subprocesses/credentials; no LSP/debugger/full Docker UI |
| S4 | Platform IDs + structured prerequisites | A + Linux binary compatibility model | Keep canonical `os-arch` IDs; no arch-first rename; no loongarch/riscv64 before CI evidence; optional additive prerequisites (`libc: glibc|musl|static`, `glibc_min`, `libstdcxx_min`, optional kernel/distro/macOS/MSVC) outside ID; distro names never in platform IDs; Phase 2c/3 host/ELF validation before execution/import; glibc `(major,minor)` PEP 600 comparison, libstdc++ symbol-version check, static/musl rules, stable PLATFORM diagnostics; release baseline metadata + old-glibc smoke test; no glibc bundling |
| S5 | Toolchain resolution/managed tools | A | Explicit `[env.*]` binding + host-first discovery; Phase 2 narrow managed store `pixi`/optional `uv` only; no `mode` selector, implicit adapter-default discovery, external manager delegation, managed compilers/engines/plugins, or toolchain Bundle; lock source/path/digest, frozen verify-only |
| S6 | Dependency authority/config schema | A | Native manifests own project-internal deps/locks only; cross-target edges explicit typed `needs`; no manifest auto-inference of cross-target edges; reject `[workspace] members`, singular `[target.*]`, untyped mixed `deps`, target `outputs`, TOML condition/interpolation; static TOML + deterministic matrix/template (matrix/template superseded by D64 #4 named `platform_sets`); `why`/`explain` not cache-miss before cache exists |

## 13.5 Third-round expert-panel review adjudications (D64, 2026-12-21, user-adjudicated one by one)

A five-role expert panel (contract correctness, runtime/scheduler/Linux compatibility,
extension faces/supply chain, community practice/long-term, security/DX/feasibility)
audited the D56-D62 architecture baseline across 48 dimensions with live web research on
2026-12-21 and merged findings into 13 adjudication points, all ruled A:

| # | Decision | Ruling | Key consequence |
|---|---|---|---|
| 1 | Lockfile portability and identity | A | Committed lock is portable per-platform resolution only (logical tool/provider/env identities, concrete QuickJS version, explicit input digests, informational CLI/adapter versions excluded from identity); host paths/digests in local state/provenance; host A lock validates on host B |
| 2 | Frozen/hermetic and probe purity | A | Three honest tiers (locked resolution / PolyOrch no network-install-lock-env write / sandboxed hermetic later); plan/dry-run read-only probes only, configure explicit; Pixi/Cargo/CMake mappings explicit; --frozen allows outputs/logs/provenance; system only if explicitly locked |
| 3 | Artifact handoff and provider composition | A | One canonical artifact ref grammar and verb set; explicit producer locator + consumer binding; typed provider contribution protocol with conflict diagnostics; copy/link host-side, containers see mount |
| 4 | Config schema v1 completion | A | Closed schema: no free-form metadata, single provider per binding, named platform_sets replace matrix magic, add requires_host/timeout/exclusive/limits/group/native/process/typed selectors; all examples valid |
| 5 | v1 adapter/provider contracts | A | Normative capability cards + trait semantics (readonly/configure probe, cancel, events, limits, secrets, contributions, bounded jobs); CMake out-of-tree enforced; Cargo package/profile/features native selectors + JSON messages + mode flags; process manifest reuses task schema; Pixi manifest/lock/environment fields |
| 6 | QuickJS source, pin, security, notices | A | Pin official Bellard QuickJS 2026-06-04 snapshot with digest/license/patches; disable bytecode and std/os; own update/CVE/fuzz+ASan policy; third-party notices in releases; runner is resource/fault isolation not security sandbox |
| 7 | JS host API and runtime contract | A | Minimal complete polyorch.fs (copy/link shared registry + read/write/mkdir/readDir/stat/remove/rename; workspace read, writes only declared outputs), read-only task context, logs/failure mapping, workspace-only relative ES modules, deterministic clock/random/TZ, default limits, generated .d.ts |
| 8 | Filesystem safety and archive extraction | A | fd-relative confinement (openat2/dirfd fallback), reject special/multi-link files, symlink/glob/metadata rules, atomic replace only file/symlink/empty dir (non-empty fails), secure allowlist archive extraction into private 0700 temp + atomic move, cache permissions/reverify |
| 9 | Scheduler and execution lifecycle | A | Deterministic plan and per-task event order only; persistent token pool + GNU jobserver + bounded-adapter capability else exclusive; output/resource conflict serialization; timeout/cancel TERM-grace/KILL + process group/subreaper (+optional cgroup); fixed 0-3 exit/status matrix; workspace single-writer lock; private run dirs; bounded backpressure preserving lifecycle events |
| 10 | Provenance, artifacts, secrets, release guard | A | Dedicated provenance/artifact schema/version written by core in private run dir; canonical tree SHA-256 (sorted paths/types/exec bit/content/symlink target, no timestamps/owner); core recomputes adapter/plugin metadata; secrets precedence + missing pass_env fails + honest streaming literal redaction; release guard exact git porcelain-v2 start/end clean check/tracked config-lock-scripts/no dev override/lock match; unsigned local provenance |
| 11 | CLI, machine contract, schema/diagnostics inventory | A | Four contracts/version fields and schema files (config schema, lock schemaVersion, machine interface query/event/diagnostic schemaVersion, provenance/artifact schemaVersion); unified selector grammar and commands/flags incl. clean/env install/leaf fs; query single JSON always, execution NDJSON ending runFinished; diagnostic object/registry aligned with help; strict config vs additive machine tolerance matrix |
| 12 | External plugins and JSON-RPC protocol | A | [plugins.<id>] table (kind/command/clean env/secrets), no PATH/download, lock/provenance identity+local digest verification, trust=code execution, core recomputes metadata; full four-face methods/notifications/errors/cancel/lifecycle/version/limits spec; four-face fake fixtures + negative tests gate exposure |
| 13 | Phase sequencing, scope, measurement, governance | A | Phase 0 split 0a decisions/basis -> 0b freeze gate; Phase 1 split 1a core slice -> 1b release/adoption; add init/doctor/log controls/dependents query/cache-key descriptor; fresh-CI pinned setup-pixi docs; unconditional old-glibc pinned-image smoke; Phase 2 split 2a-1 protocol -> 2a-2 providers/store/parallel/attestations/SARIF+JUnit exporters, MCP then TUI then IDE; Phase 3 opt-in export/metric definitions + benchmark protocol; docs single-source + CONTRIBUTING/SECURITY/DCO/license transition/credential backup |

Write-back: updated `docs/plans/next-gen-orchestrator/{DESIGN,PLAN,ARCHITECTURE}.md`,
`docs/architecture.md`, `docs/derived/`, `docs/modules/`, `docs/tutorials.md`,
root README/AGENTS/constraints/status, and `.agents/memorys/decisions.md` (D64).

## 13.6 Contributor bootstrap and onboarding adjudications (D65, 2026-12-21, user-directed)

After D64, the user selected a single-script, foolproof contributor bootstrap modeled on
vcpkg and requested discussion of compiler acquisition, China mirrors, and virtual
environments; the final ruling is A+ with these points:

| # | Decision | Ruling | Key consequence |
|---|---|---|---|
| B1 | Single bootstrap entry, help, flags | A+ root `bootstrap.sh` for v1 Linux x64 (no `.bat`/`.ps1` until Windows CI in Phase 2c); `-h`/`--help` side-effect-free exit 0; unknown arg exit 2; failure exit 1; flags `--mirror cn`, `--release`, `--install-compiler`, `--no-install-compiler` | Released-binary users need no Rust/C compiler/bootstrap; `polyorch init`/`doctor` remain product commands; old governance `bootstrap.sh` not carried |
| B2 | System compiler auto-install (A+) | Detect `CC`/`cc`/`gcc`/`clang` with compile+link probe; existing virtual-env/`CC` used without install; missing compiler prints exact OS package-manager command, interactive `[Y/n]` default Y via root/sudo, non-interactive default no mutation + exit 1, explicit `--install-compiler` unattended, `--no-install-compiler` forbids writes; no system upgrade/rc/global Cargo-config writes/overwrite/compiler curl\|sh | Friendly out-of-box behavior while keeping auditability; no built-in Zig/Pixi/Nix default; optional Dev Container docs are zero-host-change path |
| B3 | Rust/lockfile/mirrors | Commit `rust-toolchain.toml` (exact stable pin + rustfmt/clippy + minimal; concrete version in Phase 0a), `Cargo.lock`, workspace `rust-version` + CI MSRV; bootstrap downloads pinned `rustup-init` version+SHA-256 from `RUSTUP_UPDATE_ROOT`, verifies then installs per `--no-modify-path`; `--mirror cn` invocation-scoped (TUNA rustup + RsProxy sparse crates via temporary config), never writes user/repo Cargo or shell config; OS package mirrors system-owned | vcpkg-style pinned-tool bootstrap; repo dev tooling separate from runtime `--frozen`/D62-S5; no auto geo-detect/default mirror |

Evidence (checked 2026-12-21): vcpkg current bootstrap script and Microsoft Learn docs
(prerequisite checks/per-distro hints, pinned checksum tool download, no compiler
install); uv CONTRIBUTING and rust-lang/cc-rs docs (Rust + system C compiler required;
cc-rs does not ship compiler); Rust Book/rustup book (`rust-toolchain.toml`, track
`Cargo.lock`, `RUSTUP_DIST_SERVER`/`RUSTUP_UPDATE_ROOT`); TUNA/RsProxy mirror docs;
VS Code Dev Containers, Nix `nix develop`/NixOS Wiki Rust, Pixi Rust/compiler docs,
Zig C-compiler docs; versioned rustup-init archive URL checked on official + TUNA.
Full URLs/caliber in DESIGN §11.

Write-back: updated DESIGN/PLAN/ARCHITECTURE and root architecture baseline, environment/
outline/cli/tutorials, modules, README/README_zh/AGENTS, constraints, status, generated
layers, and decisions D65.

## 14. Appendix: Key Historical Decisions

| Decision | Content |
|---|---|
| D1 | Port generic toolchain from predecessor; remove domain residue |
| D2 | English artifacts; Chinese only in chat and plan zone (C4) |
| D3 (amended) | Lua/Xmake-addon delivery retired; CMake helper surface becomes v0.1 delivery |
| D4 | All build-affecting configuration pinned in repo |
| D5 / D16 | Bridge discovers/derives/forwards; CMake-first; Xmake reference/package source |
| D6 | Original addon declaration/lockfile retired with D16 |
| D7 | VS Code first-class; three IDE-agnostic contract facts |
| D10 | Sibling multi-language repo validation target; name only in git-excluded plan zone |
| D11 | CMake-surface naming layering |
| D12-D15 | Pixi helper; Rust face dual toolchain; full port; system-rust-first |
| D17 | Artifact bytes may be staged; configuration may not be transcribed |
| D18 | Rust face full-port completion record |
| D19-D22 | Tool discovery PREFIX ownership; ctest injection; namespaces; cache variable syntax |
| D23-D24 | VS Code debug face shape and launch.json |
| D25-D26 | Language binding triangle must ship |
| D27-D28 | Example naming and fused-tree namespace |
| D29 | Node/npm bridge |
| D31 | xmake/xrepo skills leave loader; move to reference zone |
| D32-D38 | Python face, Node debug, source mount, TS source map |
| D39 | Embedding sentinel first-wins; CXX/3.25 prerequisites |
| D40-D42 | EXAMPLE, NATIVE debug, LIB kind |
| D43-D46 | pnpm workspaces, clean range, CTest keywords, install parity |
| D47-D49 | Node strip, bootstrap hint, execution-truth PATH/LIBCLANG |
| D50 | Third-party dependency face: acquire, build verb, manifest identity, cache, providers, vcpkg/conan lanes |
| D51 | Bootstrap tool injection contract; no PATH prepend; 0.9.2 |
| D55 | Repo-audit adjudications (governance) |
| D56 | Next-generation whitepaper adjudications: polyorch name, English docs, direct replacement, TOML boundary, MVP slice, JSON-RPC stdio, prebuilt release, Linux/Pixi, four extension faces, MIT OR Apache-2.0 |
| D57 | Ecosystem integration model: four extension faces, coupled suites vs orthogonal providers, artifact edges, lock semantics, task extension model; xmake/xrepo lens only |
| D58 | Script runtime policy: env-provider interpreters, no bundled runtime, Python default glue, Lua ecosystem-only, Starlark deferred to backlog |
| D59 | Revised next-generation plan/architecture/design docs; updated docs hub/current architecture pointer; closed stale O4 status item |
| D60 | Expert-panel review adjudications: locked/frozen modes, lock content/JCS, explicit bindings/platforms/refs, task security, tool bootstrap, release/version/wrapper, protocol freeze gate, sequential scheduler/CLI contract |
| D61 | Remaining open-item adjudications: branch topology, managed tool store, attestation-first release/channel policy, parallel scheduler contract, diagnostic registry/schema evolution, Phase 2 waves and Phase 3 measured triggers |
| D62 | Second-round adjudications: embedded QuickJS single JS script stack + copy/link operation registry; Bundle/CAS/cache Phase 3; CLI-first client order; platform prerequisites + Linux binary compatibility model; explicit toolchain binding/narrow managed store; explicit typed needs/static config authority |
| D63 | Project documentation revised to the D56-D62 target baseline |
| D64 | Third-round expert-panel review: 13 adjudications (lock/frozen/config/adapters/QuickJS/JS API/fs/scheduler/provenance/CLI/plugins/phases) |
| D65 | Contributor bootstrap: single `bootstrap.sh` with A+ system compiler auto-install, side-effect-free `-h`, opt-in China mirror, existing `CC`/virtual-env reuse, no built-in Zig/Pixi/Nix |
| ModuKit D64-D67 | PolyOrch as ModuKit orchestration layer; pixi/mise split; CMake root assembly; gitlink sole version authority; doctrine boundary |

### 14.1 Fast reference of session recommendations

| Topic | Current recommendation / ruling |
|---|---|
| Position | Multi-language, multi-platform workspace orchestrator/control plane; does not replace native build systems |
| Implementation language | Rust |
| Primary config | Closed static TOML with named `platform_sets` and single-provider bindings (no matrix/template expressions) + JSON schema; explicit bindings/typed `needs`; native manifests own internal deps only; no cross-target auto-inference, `members`/untyped deps/target outputs/conditions (D60/D62/S6, D64 #4) |
| Scripts | Single embedded QuickJS JS stack (vendored/static, same-binary isolated runner + limits; `runtime = "js"`); built-in `copy`/fs `link` ops shared through one Rust registry exposed as TOML tasks/leaf CLI/JS host bindings; no external Python/Node/Lua orchestration runtime or duplicate script libraries; no arbitrary shell host binding; Starlark backlog only (D62/S1) |
| Dynamic extension | Built-in Rust traits for four faces; external adapter/provider JSON-RPC process (protocol frozen in Phase 2a-1 after four-face fixtures pass); WASM later; no Lua/Python as primary config |
| Lock/frozen | `polyorch.lock` portable per-platform resolution/plan only, RFC 8785 JCS; `--locked` immutable lock + locked provisioning; `--frozen` locked + no PolyOrch network/download/install/lock-env writes + providers locked/verified, host never claimed OS-hermetic (D64 #2); artifact digests in provenance |
| Scheduler/CLI | v1 sequential deterministic topological execution; Phase 2 opt-in `--jobs N` with jobserver/exclusive/conflict rules; single-JSON queries, NDJSON execution events ending `runFinished`, immutable diagnostic codes/registry; four independent schema versions (config strict exact-match; machine contracts additive/unknown-tolerant, D64 #11), exit codes 0-3; plan/dry-run |
| Distribution/trust | v1 Releases + SHA-256 integrity only; Phase 2 GitHub Immutable Releases + Artifact Attestations (wrapper optional verify), channels one-at-a-time on demand; managed tool store only `pixi`/optional `uv` via pinned catalog |
| Expansion | Phase 0 split 0a decisions/basis → 0b schema freeze; Phase 1 split 1a core → 1b release/adoption; Phase 2 split 2a-1 protocol/fixtures → 2a-2 providers/store/parallel/attestations/exporters, then 2b adapters by fixture order → 2c platforms by CI + structured prerequisite probe/validation; Phase 3 only on measured triggers + ruling; benchmark 100/1k/10k targets before SLOs; branch `next` + old line maintenance-only (D64 #13) |
| Linux compatibility | Canonical `os-arch` IDs + optional structured prerequisites beside ID (libc/glibc/libstdc++/kernel/distro/macOS/MSVC); glibc `(major,minor)` PEP 600 check, `GLIBCXX_*` symbol-version check, static/musl rules, pre-run diagnostics; release baseline metadata + old-glibc smoke; no glibc bundling; no unverified arch claims (D62/S4) |
| Clients | v1 CLI + single-JSON queries + NDJSON events/exit codes only; TUI Phase 2 thin client after contract stability; MCP before IDE plugin; Web deferred with loopback/read-only/token-for-writes rule; clients never own subprocesses/credentials (D62/S3) |
| Cache/Bundle | No v1 CAS/Bundle/cache/CacheBackend/BundleStore; future Bundle+CAS requires separate manifest/CAS/GC/trust/license/prerequisite design and trigger ruling; lock never stores output digests (D62/S2) |
| Plugin architecture | Built-in Rust traits; external JSON-RPC 2.0 over stdio; no dynamic-library ABI plugin in v1 |
| xmake/xrepo | Borrow DSL, rule/task/plugin, multi-package-manager integration; optional adapter/provider only |
| Project integration | `polyorch.toml` + `polyorch.lock` + optional `.polyorch-version`/wrapper; no default Rust crate or submodule dependency |
| Contributor bootstrap | Single root `bootstrap.sh` (v1 Linux x64): `-h`/`--help`, A+ compiler probe/consent auto-install or `--install-compiler`, `--no-install-compiler`, `--mirror cn` invocation-scoped, `--release`; committed `rust-toolchain.toml`/`Cargo.lock`; honors existing `CC`/virtual env; no Zig/Pixi/Nix default; Dev Container optional (D65) |
| Co-development | Release locked version + dev local override + dual-track CI; monorepo only for tight coupling |
| Artifacts | Record origin, environment, toolchain, input/output digests, PolyOrch origin; dev artifacts blocked from release |

### 14.2 Main source documents (live)

- PolyOrch `docs/whitepaper.md` (frozen v1.0 record)
- PolyOrch `docs/architecture.md` (D56-D65 target design baseline; D63 replacement)
- PolyOrch `docs/derived/{adapters,cli,environment,naming,competitive-analysis,outline}.md`
- PolyOrch `.agents/memorys/decisions.md` and `decisions/D0001-D0051.md` (D1-D65)
- PolyOrch `.agents/memorys/status.md`
- PolyOrch git log (245 commits at the v0.3 whitepaper write-back, HEAD `539fc91`, 0.9.2; later doc commits follow)
- [ARCHITECTURE.md](./ARCHITECTURE.md), [DESIGN.md](./DESIGN.md), [PLAN.md](./PLAN.md) (companion next-generation docs)
- ModuKit `docs/reference/polyorch.md`, ModuKit decisions D64-D67 and history archive
- 2026-12-15 to 2026-12-18 discussion records and live web references recorded in the
  adjudication walk

### 14.3 Closing note

PolyOrch's history moves from a broad whitepaper to a usable CMake orchestration surface
and then to a standalone control plane. Its long-term value is not locking in one build
tool, but keeping principles proven by history: native tools stay authoritative, build
inputs are pinned in the repo, bridges only connect, configuration and artifacts are
auditable, and specs plus decisions keep evolving. The next generation extends the proven
CMake surface and consumer experience into a multi-language, multi-platform, AI-era
workspace control plane: Rust core, TOML config, process-isolated adapters, orthogonally
composed environment/dependency/execution providers, prebuilt distribution, dual-track
co-development, and structured JSON/UI/AI interfaces.

No next-generation code has been written yet. The main risk is that the third-generation
architecture remains unprototyped, especially TOML boundaries, external plugin protocol,
dual-track co-development, and release supply-chain governance; these require maintainer
rulings and small spikes after the MVP rulings recorded above.
