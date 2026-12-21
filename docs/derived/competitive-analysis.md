# Competitive Analysis

> **Positioning summary, not a benchmark.** The frozen v1.0 record's competitor table
> (whitepaper §7) is historical; claims without primary sources stay marked `TBD` (C2).
> External facts below were verified in the D56-D62 research (2026-12-21); D64 later
> added explicit reverse-dependency query/init/doctor, standard CI exporters (Phase
> 2a-2), and plugin protocol/pinning aligned with LSP/BSP/MCP/JSON-RPC precedents. Treat
> all performance/qualitative comparisons as TBD until measured (C2).

## Competitor Practices (Verified Surface)

| Project | Documented approach (primary source, 2026-12-21) | Implication for PolyOrch |
|---|---|---|
| Bazel | BUILD files use Starlark; dependencies are explicitly declared in BUILD files; remote cache/execution are optional layers with explicit action inputs/outputs and digest-addressed CAS (`https://bazel.build/concepts/dependencies`, `https://bazel.build/concepts/build-files`, `https://bazel.build/remote/caching`) | PolyOrch adopts explicit cross-target edges and a strict native-vs-orchestration authority split, but does not become a Bazel-style rule/action engine |
| Buck2 | Rust core extended by Starlark (deterministic, immutable) rules; hermetic builds and remote execution/caching (`https://buck2.build/docs`, `https://buck2.build/docs/concepts/architecture`) | Validates Rust + explicit contracts + isolation; PolyOrch keeps native build tools and uses JSON-RPC/stdio for third-party extensions rather than a rules language |
| Nx | Plugins infer tasks/project graph from tool configs and source imports; explicit configuration overrides inferred tasks; caching/remote cache and TUI are layered features (`https://nx.dev/docs/concepts/inferred-tasks`, `https://nx.dev/docs/features/multi-language-support`, `https://nx.dev/docs/kb/terminal-ui`) | Shows convenience of inference for JS-centric monorepos; PolyOrch keeps explicit typed edges for cross-language determinism and treats TUI as a later thin client |
| Turborepo | Static `turbo.json` config; task outputs/inputs drive local and optional remote caching; TUI is optional `--ui=tui` (`https://turborepo.dev/docs/reference/configuration`, `https://turborepo.dev/docs/core-concepts/remote-caching`) | Validates static config + opt-in cache/TUI boundaries; PolyOrch defers cache/Bundle to measured Phase 3 triggers |
| Nix / OCI artifact registries | Content-addressed store, binary caches/substituters, signed non-content-addressed paths, store GC (`https://nix.dev/manual/nix/2.26/glossary`, `https://nix.dev/tutorials/nixos/binary-cache-setup`); OCI/ORAS artifact distribution uses immutable digests and mutable tags (`https://oras.land/docs/concepts/artifact`) | Confirms Bundle/CAS distribution is a separate mature infrastructure that needs manifest/trust/license/GC design; not part of PolyOrch v1 |
| colcon | ROS 2 meta-build tool with package discovery/build dispatch and extension points (`https://colcon.readthedocs.io/en/main/developer/design.html`) | PolyOrch wraps colcon as a later BuildAdapter rather than reimplementing ROS workspace semantics |

Historical rows for Aster, moon, Pants, and Guild in the frozen v1.0 record are not
re-verified here; their positioning claims remain `TBD` and must not be treated as
authoritative.

## PolyOrch Differentiation (D56-D62 research; updated by D64)

1. **Native tools stay authoritative with explicit orchestration.** PolyOrch connects
   existing CMake/Cargo/ecosystem projects without rewriting build logic, copying native
   manifests, or replacing package managers. Cross-target edges are explicit typed `needs`
   (`target:`, `task:`, `artifact:`), while native tools own their internal dependency
   graphs and locks.
2. **Four orthogonal extension faces.** BuildAdapter, Toolchain/EnvironmentProvider,
   DependencyProvider, and ExecutionProvider are composed independently (for example a
   Pixi environment can run on host or in a locked container, while vcpkg/Conan supply
   orthogonally). Third-party extensions use JSON-RPC 2.0/stdio after a Phase 2 protocol
   freeze gate; no dynamic-library ABI or plugin soup.
3. **Self-contained single-binary script stack.** Embedded QuickJS (pinned, vendored,
   static) gives immediate offline script execution with an isolated same-binary runner,
   workspace-confined host fs API, and no external Python/Node/Lua orchestration runtime.
   Built-in `copy`/`link` operations have one Rust implementation exposed as TOML tasks,
   leaf CLI, and generated JS host bindings.
4. **Configuration is data; platform compatibility is structured.** Static TOML with
   canonical `os-arch` IDs and optional structured prerequisites beside the ID
   (libc/glibc/libstdc++/kernel/distro/macOS/MSVC), pre-run checks (PEP 600 glibc tuple,
   `GLIBCXX_*` symbol versions, static/musl rules), and no TOML condition/interpolation
   language. Diagnostics are immutable `POLYORCH_<AREA>_<SLUG>` codes with a registry.
5. **Reproducibility and release honesty.** Lock records portable per-platform
   resolution/plan only (no output content digests); `--locked` asserts lock without
   writing but may provision locked environments; `--frozen` adds no PolyOrch network/
   download/install/environment/lock writes and requires locked/verified providers, with
   no OS-hermetic claim on host execution; v1 SHA-256 is explicitly integrity-only, with
   GitHub attestations/signing/channels gated to Phase 2/3.
6. **Evidence before scale.** Task cache, affected analysis, remote execution, CAS/Bundle
   export/import, WASM plugins, offline mirrors, SBOM, and extra config languages are
   Phase 3 candidates requiring measured triggers and a new ruling; no daemon/cache/remote
   before evidence.

## Related Docs

- [`../architecture.md`](../architecture.md)
- [`./outline.md`](./outline.md)
- [`./naming.md`](./naming.md)
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §11 (C2 evidence notes)
- [`../whitepaper.md`](../whitepaper.md) (frozen v1.0 historical record)
