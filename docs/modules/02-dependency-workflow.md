# Dependency and Development Workflow

> Part of the [module reference](./00-overview.md). Target workflow for the
> next-generation replacement (D56-D62), not implemented yet.

## How a Project Uses PolyOrch

| Form | Mechanism | Use |
|---|---|---|
| Released CLI + workspace pin | `polyorch.toml` + `polyorch.lock` + optional `.polyorch-version` exact `X.Y.Z`; wrapper `tools/polyorch` verifies SHA-256, caches exact version/platform atomically with lock, works offline from cache | Production / CI |
| Dev override (local) | `.polyorch.local.toml` (recommended gitignored) `source = "../polyorch"`; precedence CLI `--source` > env `POLYORCH_DEV_SOURCE` > `.polyorch.local.toml` > `.polyorch-version` lock | Local iteration; rejected under `--locked` and `--frozen` |
| Script / task execution | Embedded QuickJS in `polyorch` binary (`runtime = "js"`); built-in ops via TOML tasks/leaf CLI/JS host; external native tools via adapters or `exec` command tasks | No external Python/Node/Lua orchestration runtime required |
| Environment | Explicit `[env.*]` EnvironmentProvider binding (v1 Pixi + explicit `system` non-hermetic); host-first PATH discovery recorded; Phase 2 narrow managed store `pixi`/optional `uv` via explicit `polyorch tool install` | Reproducible toolchains while native tools stay authoritative |

- Release trust: v1 checksums are integrity-only (not publisher authentication); Phase 2
  adds GitHub Immutable Releases + Artifact Attestations and package channels one at a
  time on demand with documented ownership/rollback (D61/R3).
- No implicit tool-binary downloads; build commands never auto-install tools (including
  `--locked`); `--frozen` verifies existing locked tools/digests and never installs.
- No toolchain Bundle/CAS/Bundle export/import in v1; Bundle/CAS is a Phase 3 trigger
  candidate (D62/S2).

## Lockfile and Native Lock Relationship

`polyorch.lock` records resolution/plan only: PolyOrch/schema versions, workspace and
target-graph digests, platform matrix, adapter/provider versions, native lock paths and
digests, environment snapshot including embedded QuickJS engine version, tool
source/path/digest, and artifact plan ids/kinds/selectors. It never duplicates every
package version or stores build-output content digests; native locks (Cargo.lock,
pixi.lock, uv.lock, vcpkg baseline, conan.lock, etc.) remain authoritative. Canonical
hashing uses RFC 8785 JCS semantics; comparison is reformat-invariant.

Modes:

- **default:** probes/resolves, may write lock atomically, may materialize environments
  through providers.
- **`--locked`:** asserts manifest/inputs/native locks/resolution match lock; never writes
  lock; may materialize missing locked environments/download locked packages; explicit
  `system`/non-hermetic allowed but recorded `hermetic: false`.
- **`--frozen`:** locked behavior + no network/downloads/installs/environment writes +
  hermetic-only; locked tools/environments must already exist; dev overrides rejected;
  embedded QuickJS needs no interpreter download.

## Branch, Release, and Co-Development Policy

- **Branch topology (D61/R1):** replacement implementation lives in the same repository on
  a long-lived branch (working name `next`); history and governance assets (`.agents/`,
  `scripts/agents/`, gates, memory, plans) are preserved; old product tree is removed on
  the new branch; old CMake line is maintenance-only (security/blocking fixes only) until
  v0.1.0 cutover switches default branch, archives/tags the old line, and publishes a
  manual migration guide. No compatibility layer.
- **Release artifact:** GitHub Releases Linux x64 archive
  `polyorch-v0.1.0-x86_64-unknown-linux-gnu.tar.gz` + `.sha256`; dual license MIT OR
  Apache-2.0; no release from dirty tree; embedded QuickJS statically linked; release
  metadata records measured Linux compatibility baseline and old-glibc smoke test.
- **Versioning:** `polyorch` requirement in `polyorch.toml` is a semver range; `schema` is
  integer exact-match; `.polyorch-version` is exact `X.Y.Z`; wrapper checks both; no
  automatic config/lock migration (future explicit `polyorch migrate`).
- **Co-development:** local dev override points at a working copy while CI uses the
  released pinned version; dev provenance is marked `dev` with commit/dirty state and
  never labeled release; old/new branches remain isolated by branch policy.

## Related Documents

- [`./01-contract.md`](./01-contract.md)
- [`../architecture.md`](../architecture.md) §6, §9
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §4, §8
- [`../plans/next-gen-orchestrator/PLAN.md`](../plans/next-gen-orchestrator/PLAN.md) Phase 0-1
