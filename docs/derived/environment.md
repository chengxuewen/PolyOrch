# Environment, Platforms, and Dependencies

> **Authoritative for the environment, platform, and dependency product surface** of the
> next-generation replacement (D56-D62); not implemented yet. The frozen v1.0 record's
> Xmake/Pixi dependency narrative is historical; old CMake helpers on this branch are
> maintenance-only (D61/R1).

## Script Runtime: Embedded QuickJS (D62/S1)

PolyOrch's orchestration script stack is deliberately self-contained and independent of
host language environments:

- **Single stack:** pinned, vendored QuickJS statically linked into the `polyorch` binary
  (build-time C compiler only; release binary self-contained and offline for scripts).
  Script tasks are JS/ES modules (`.js`/`.mjs`, explicit `runtime = "js"`).
- **Isolation:** scripts run in a self-spawned same-binary isolated runner subprocess with
  captured logs/exit, cancellation/process-tree cleanup, and time/instruction/memory limits.
- **Host API:** workspace-confined `polyorch.fs.*`/task context only; no arbitrary shell or
  child-process binding in v1; host scripts are not claimed as OS-level sandboxes
  (Docker/Podman ExecutionProvider is Phase 2).
- **Single implementation:** built-in `copy`/`link` operations live in Rust and are exposed
  uniformly as TOML tasks, leaf CLI (`polyorch fs copy`/`fs link`), and JS host bindings
  (`polyorch.fs.*` + `.d.ts`); no duplicate PolyOrch-maintained script library exists.
- **No external orchestration runtime:** v1 does not bundle or require external Python/
  Node/Lua interpreters for PolyOrch scripts; Boa is rejected; Starlark remains backlog
  only for config macros. Project-native Python/Node/Lua toolchains remain supplied by the
  project environment for native adapters (Phase 2b), not as PolyOrch's script stack.
- **Packaging:** archive/package formats and compiler/linker steps stay with native tools;
  adapter `pack`/`install` or `exec` tasks invoke them; JS scripts generate layouts/
  manifests.

## EnvironmentProvider and Tool Discovery (D60/A5, D62/S5)

`[env.*]` bindings (explicit on targets/tasks or via `[defaults]`) select the active
EnvironmentProvider; v1 supports Pixi (`pixi.toml`/`pixi.lock` authoritative) plus an
explicit `system` fallback marked `non-hermetic`. Provider binaries and tools are never
bundled; PolyOrch's core does not bundle compilers or interpreters (embedded QuickJS is
part of the binary by design).

- **v1 discovery order:** explicit config/path (normal/`--locked` only, recorded) → host
  PATH (record path/version as host-provided); provider returns exact executable paths and
  explicit environment deltas; PATH injection is recorded, never globally prepended.
- **Phase 2 narrow managed store:** `pixi` and optional `uv` only; built-in pinned catalog
  version/platform -> official upstream URL + SHA-256; explicit
  `polyorch tool install <name>@<version>` only; no online `latest`; mirror/proxy override
  must match the same built-in digest; platform cache with temp download, digest
  verification, atomic extract/move under file lock; `polyorch tool list|verify|remove`;
  no background auto-update; build commands never auto-install (including `--locked`);
  `--frozen` verifies existing locked tools/digests and never installs.
- **No automatic breadth:** no `mode = auto|managed|system|path`, no implicit adapter-
  default discovery, no core delegation to rustup/mise/proto, no managed compilers/
  container engines/plugin binaries, and no toolchain Bundle in v1 (D62/S2/S5). External
  managers may live inside a project environment or future provider implementation, never
  as hidden core resolution.
- All host tools are recorded with source (`managed|host`), path, version, and executable
  digest in lock/provenance; missing tools fail with stable diagnostics/fix hints.

## Platforms and Linux Binary Compatibility (D62/S4)

Canonical platform IDs are short `os-arch` names; adapters/providers translate at the
boundary:

| Canonical ID | Rust triple (example) | Pixi subdir | CMake system / proc |
|---|---|---|---|
| `linux-x64` | `x86_64-unknown-linux-gnu` | `linux-64` | `Linux` / `x86_64` |
| `linux-arm64` | `aarch64-unknown-linux-gnu` | `linux-aarch64` | `Linux` / `aarch64` |
| `macos-x64` | `x86_64-apple-darwin` | `osx-64` | `Darwin` / `x86_64` |
| `macos-arm64` | `aarch64-apple-darwin` | `osx-arm64` | `Darwin` / `arm64` |
| `windows-x64` | `x86_64-pc-windows-msvc` | `win-64` | `Windows` / `AMD64` |
| `android-arm64` | `aarch64-linux-android` | `android-aarch64` (when available) | Android NDK triple |
| `ios-arm64` | `aarch64-apple-ios` | n/a | Xcode SDK |

v1 validates only `linux-x64`. Phase 2c adds Linux arm64 → macOS (per available runners) →
Windows x64 only after CI runner verification; unsupported combinations produce explicit
SKIP (exit 3). No arch-first rename and no loongarch64/riscv64 support claims before CI
evidence; musl or new architecture variants require later additive schema/CI decisions.

**Structured prerequisites** are optional additive fields beside the platform ID, never
inside it:

```text
libc: "glibc" | "musl" | "static"
glibc_min: "2.17"                  # only with libc=glibc
libstdcxx_min: "GLIBCXX_3.4.19"   # C++ symbol-version baseline, not a GCC-version guess
linux_kernel_min: "..."            # optional; default unset
distro_constraint: ...             # optional predicate, default None; os-release matching
macos_min_version / msvc_runtime_min  # later platform phases
```

Linux binary compatibility flow (Phase 2c/3 before execution/import):

1. Match canonical platform; static artifacts (`libc = "static"`) skip libc checks;
   dynamic glibc artifacts require host glibc and compare `(major, minor) >= required`
   (PEP 600 semantics; glibc maintains backward compatibility across versions).
2. C++ dynamic artifacts check host `libstdc++.so.6` for the highest required
   `GLIBCXX_*`/`CXXABI_*` symbol versions; musl dynamic artifacts require the musl loader.
3. Optional kernel/distro predicates check host kernel and `/etc/os-release`; distro
   constraints default to None and distribution names never enter platform IDs; distro
   package names (for example Debian/Ubuntu `libc6`/`libstdc++6`, RPM `glibc`/`libstdc++`,
   Alpine `musl`/`libstdc++`) are diagnostic hints only.
4. Prerequisites may be explicitly declared or derived from ELF inspection (`PT_INTERP`,
   `DT_NEEDED`, `.gnu.version_r`); explicit declarations may raise but not lower detected
   requirements; failures produce stable PLATFORM-domain diagnostics listing required vs
   found values before launch/import.
5. PolyOrch release/artifact CI records its measured glibc/libstdc++ baseline and runs an
   old-glibc baseline smoke test; never bundles glibc. Explicit declarations for non-ELF or
   static packages remain allowed (`TBD` probe/libraries in Phase 2c).

## DependencyProvider

v1 has no external DependencyProvider; native manifests/locks remain authoritative for
project dependencies. Phase 2a adds vcpkg and Conan providers (native `vcpkg.json`/baseline
and `conan.lock`/profiles remain truth; no transcription into `polyorch.toml`; independent
namespaces and conflict diagnostics; no second package lock). Conda/provider contract and
optional Xrepo follow only on real demand. Container execution (Docker/Podman) is an
ExecutionProvider capability, not a dependency provider; image packaging is a separate
target/artifact.

## Lock, Frozen, and Reproducibility

- `polyorch.lock` records resolution/plan only: schema/PolyOrch version, canonical target
  graph/platform digest, adapter/provider versions, native lock paths/digests, environment
  snapshot (including embedded QuickJS engine version), tool source/path/digest, and
  artifact plan. It never stores output content digests.
- Modes: default may resolve/write lock and materialize environments; `--locked` never
  modifies lock but may materialize locked environments; `--frozen` = locked + no network/
  downloads/installs/environment writes + hermetic-only. Explicit `system` fallback is
  `non-hermetic` and fails under `--frozen`; dev overrides rejected under both locked and
  frozen.
- Canonical hashing uses RFC 8785 JCS semantics; comparison is reformat-invariant.
- Provenance records toolchain/interpreter path/version/provider, environment snapshot,
  script path/digest, embedded QuickJS/PolyOrch version, structured platform prerequisites,
  input/output digests, gate results, and secret names only (never values).

## Related Docs

- [`../architecture.md`](../architecture.md)
- [`./adapters.md`](./adapters.md)
- [`./cli.md`](./cli.md)
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §3.1, §4, §5.2-5.4, §11 (C2 sources)
- [`../plans/next-gen-orchestrator/PLAN.md`](../plans/next-gen-orchestrator/PLAN.md) Phase 1/2c

## External Source Notes (C2)

- QuickJS — https://bellard.org/quickjs/ (small embeddable ECMAScript engine, ES2025 near-complete; 2026-12-21)
- Boa — https://github.com/boa-dev/boa (self-described experimental, no Node APIs; 2026-12-21)
- PEP 600 manylinux glibc tags / auditwheel symbol versioning — https://peps.python.org/pep-0600/, https://github.com/pypa/auditwheel (2026-12-21)
- Pixi multi-platform / conda ecosystem / system requirements — https://pixi.prefix.dev/latest/workspace/multi_platform_configuration, https://pixi.prefix.dev/latest/conda_ecosystem, https://pixi.prefix.dev/latest/workspace/system_requirements (2026-12-21)
- uv managed Python / settings — https://docs.astral.sh/uv/guides/install-python, https://docs.astral.sh/uv/reference/settings (2026-12-21)
- mise lockfile/settings — https://mise.jdx.dev/dev-tools/mise-lock.html, https://mise.jdx.dev/configuration/settings.html (2026-12-21)
- rustup overrides / implicit install discussion — https://github.com/rust-lang/rustup/blob/main/doc/user-guide/src/overrides.md, https://github.com/rust-lang/rustup/issues/4264 (2026-12-21)
- Bazel toolchains/platforms — https://bazel.build/extending/toolchains, https://bazel.build/concepts/platforms (2026-12-21)
