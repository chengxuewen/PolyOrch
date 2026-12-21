# External Providers and Third-Party Face

> Part of the [module reference](./00-overview.md). Target design for external
> dependency/execution providers and third-party extensions (D56-D62); not implemented
> yet. The old-line CMake third-party dependency face (D50) is retired with the old CMake
> line and retained in git history only.

## DependencyProvider (Phase 2a)

PolyOrch's built-in DependencyProvider supplies orthogonal external dependencies without
copying dependency configuration into `polyorch.toml`. Native manifests and native locks
remain authoritative.

| Provider | Contract |
|---|---|
| vcpkg (Phase 2a) | `vcpkg.json` + baseline/overrides remain authoritative; provider resolves/materializes and reports native lock identity; no transcription into PolyOrch config; conflict/namespace diagnostics; never writes resolution into native manifests |
| Conan (Phase 2a) | `conan.lock` + profiles remain authoritative; provider resolves/materializes and reports lock identity; independent namespace/diagnostics; no second package lock |
| Conda/environment integration | follows the EnvironmentProvider contract (Phase 2a candidate via environment/provider contracts) |
| Xrepo | optional only on real demand; capability-gated provider, never core registry |

- v1 has no external DependencyProvider (Cargo/CMake/etc. own their ecosystem dependencies
  inside BuildAdapters).
- No copying dependency configuration into `polyorch.toml`; no second package lock; every
  provider must emit a verifiable snapshot/lock digest or be marked `non-hermetic`.
- DependencyProvider failures are explicit diagnostics; optional absence degrades with
  explicit message, suspicious tool origins fail hard, capability gaps produce SKIP/failure.

## ExecutionProvider (Phase 2a)

Host is the v1 ExecutionProvider. Docker/Podman Phase 2a contract: `probe`, `run`
(command plan + environment + cwd + mounts + streaming events), `cancel`; digest-locked
image identity, explicit UID/mount/network/platform settings, stdout/stderr isolation,
rootless/platform diagnostics where available. Container image packaging is an
artifact-producing task, not an execution-provider capability.

## Third-Party Extension Protocol (Phase 2 gate)

- Phase 1 keeps an internal adapter/provider seam with fake fixtures; external processes
  are not exposed until the protocol specification is frozen and negative contract fixtures
  pass.
- Transport: UTF-8 JSON-RPC 2.0 over stdio, newline-delimited messages; stdout is
  protocol-only, logs on stderr; **batch requests rejected**; reverse requests forbidden in
  protocol v1; `initialize` negotiates protocol version/capabilities; incompatible
  versions error and terminate.
- Required flow: initialize/initialized; capability-gated `probe`, `graph`, `plan`, `run`,
  `artifacts`, `doctor`, `explain`, `shutdown`; explicit PolyOrch `$/cancelRequest` with
  cancelled requests still responding; configurable message-size limits, per-request
  timeouts, monotonic events, crash/EOF mapping, bounded backpressure, process-tree
  cleanup; `shutdown` then `exit` clean order.
- No dynamic-library plugin ABI in v1; no shared-memory/duplex/remote transport in v1.
  WASM light plugins are a Phase 3 measured-trigger candidate, not a second plugin
  mechanism before JSON-RPC is proven. CacheBackend/BundleStore are not v1 extension
  faces; Bundle/CAS needs a separate Phase 3 design/ruling (manifest, CAS/dedup, GC,
  trust/attestation, platform prerequisites, licensing, optional OCI transport).

## Evidence and Sources

External factual claims (JSON-RPC 2.0/LSP patterns, vcpkg manifest/versioning, Conan
lockfiles/profiles) are sourced in
[`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §11
(C2). Unimplemented ecosystem behavior remains `TBD` until each provider's implementation
phase verifies primary sources.

## Related Documents

- [`./01-contract.md`](./01-contract.md)
- [`../derived/adapters.md`](../derived/adapters.md)
- [`../architecture.md`](../architecture.md)
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §5-§6

## External Source Notes (C2)

- JSON-RPC 2.0 — https://www.jsonrpc.org/specification; LSP cancellation pattern — https://microsoft.github.io/language-server-protocol/specifications/specification-current (2026-12-18)
- vcpkg manifest/versioning — https://vcpkg.io/en/docs/concepts/manifest-mode, https://vcpkg.io/en/docs/users/versioning; Conan lockfiles/profiles — https://docs.conan.io/2/tutorial/versioning/lockfiles.html, https://docs.conan.io/2/reference/config_files/profiles.html (2026-12-18)
- OCI/ORAS artifact distribution — https://oras.land/docs/concepts/artifact (2026-12-21)
