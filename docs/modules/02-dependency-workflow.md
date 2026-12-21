# Dependency and Development Workflow

> Part of the [module reference](./00-overview.md). Target workflow for the next-generation
> replacement (D56-D64), not implemented yet.

## How a Project Uses PolyOrch

| Form | Mechanism | Use |
|---|---|---|
| Released CLI + workspace pin | `polyorch.toml` + portable `polyorch.lock` + optional `.polyorch-version` exact `X.Y.Z`; wrapper verifies checksum, secure-extracts into private cache atomically with lock, works offline, re-verifies cached binary before execution | Production / CI |
| Dev override (local) | `.polyorch.local.toml` (gitignored) `source = "../polyorch"`; precedence CLI `--source` > env `POLYORCH_DEV_SOURCE` > `.polyorch.local.toml` > `.polyorch-version` locked release | Local iteration; rejected under `--locked` and `--frozen` |
| Script / task execution | Embedded official Bellard QuickJS `2026-06-04` (`runtime = "js"`); built-in ops via TOML tasks/leaf CLI/JS host `polyorch.fs.*` + generated `.d.ts`; external native tools via adapters or `exec` | No external Python/Node/Lua orchestration runtime required |
| Environment | Explicit `[env.*]` single-provider binding (v1 Pixi typed manifest/lockfile/environment + explicit system non-hermetic); host-first PATH discovery recorded; Phase 2a-2 narrow managed store `pixi`/optional `uv` via explicit `polyorch tool install` | Reproducible toolchains while native tools stay authoritative |
| Plugins | `[plugins.<id>]` explicit command/clean env/pass_env/secrets; lock/provenance logical identity + local digest verification; four-face JSON-RPC protocol Phase 2a-1 | Third-party adapters/providers; equal trust to project code |

- Fresh-CI prerequisites (D64 #13): v1 does NOT download tools. `doctor` checks
  Pixi/CMake/Cargo versions with fix hints; docs/CI examples pin official setup-pixi
  action version plus CMake/Cargo prerequisites (C2 sources in DESIGN §11); no implicit
  managed-store downloads in v1 (managed store Phase 2a-2).
- Release trust: v1 checksums are integrity-only (not publisher authentication); Phase
  2a-2 adds GitHub Immutable Releases + Artifact Attestations and package channels one at a
  time on demand with documented ownership/rollback (D61/R3). Third-party notices incl.
  QuickJS MIT shipped/checked; old-glibc smoke unconditional pinned image.
- No implicit tool-binary downloads; build commands never auto-install tools (including
  `--locked`); `--frozen` verifies existing locked tools/digests, never installs.
- No toolchain Bundle/CAS/Bundle export/import in v1; Phase 3 trigger candidates (D62/S2).

## Lockfile and Native Lock Relationship

`polyorch.lock` records portable per-platform resolution/plan only (D64 #1): schemaVersion,
informational `generatedBy` (CLI/adapter versions excluded from identity), explicit input
digests (config, task scripts, adapter native manifest/lock identities), per-platform
target graph digest/adapter contract ids/provider lock identities/logical tool identities/
environment snapshot incl. concrete QuickJS version+snapshot/artifact plan. It never
duplicates every package version, stores build-output content digests, or stores host
paths/executable digests (those in `.polyorch/local-state.json`/provenance). Native locks
(Cargo.lock, pixi.lock, uv.lock, vcpkg baseline, conan.lock...) remain authoritative.
Canonical hashing uses RFC 8785 JCS; comparison reformat-invariant; host A lock validates
on host B; CLI/adapter patch upgrades no churn.

Modes (D64 #2):

- **default:** read-only probes (explicit configure when needed), may resolve/write lock
  atomically, materialize environments.
- **`--locked`:** asserts manifest/inputs/native locks/resolution match; never writes
  lock; may materialize missing locked environments through provider (`materializeLocked`;
  Pixi `pixi install --locked`); explicit `system` allowed only if already selected and
  recorded non-hermetic; no implicit tool downloads.
- **`--frozen`:** locked + PolyOrch performs no network/downloads/installs/environment/
  lock writes and requires all providers locked/verified; system/non-hermetic rejected;
  tools/environments must already exist; dev overrides rejected; embedded QuickJS needs
  no interpreter download; allowed writes are task outputs, logs/events, provenance/local
  state under `.polyorch/`; host execution not claimed OS-hermetic (adapter offline flags
  mapped; never Pixi `--frozen` as freshness-check replacement).
- `plan`/`--dry-run` only use read-only probes; `hermetic` reserved for future sandboxed
  execution; per-run private dirs/workspace write lock/logs per D64 #9/#10.

## Branch, Release, and Co-Development Policy

- **Branch topology (D61/R1):** replacement work in same repo long-lived branch (working
  name `next`); history/governance assets preserved; old product tree removed on new
  branch; old line maintenance-only until v0.1.0 cutover switches default, archives/tags
  old line, publishes manual migration guide; no compatibility layer.
- **Phase gates (D64 #13):** 0a decisions/basis -> 0b schema-freeze gate; 1a core slice ->
  1b release/adoption; 2a-1 protocol spec + four-face fixtures -> 2a-2 providers/store/
  parallel/attestations/SARIF+JUnit exporters; 2b adapters by fixture; 2c platforms CI;
  Phase 3 measured triggers with opt-in exported metrics/benchmark protocol.
- **Release artifact:** GitHub Releases Linux x64 archive
  `polyorch-v0.1.0-x86_64-unknown-linux-gnu.tar.gz` + `.sha256`; dual license MIT OR
  Apache-2.0 + `THIRD_PARTY_NOTICES`; no release from dirty tree; embedded QuickJS static;
  measured Linux compatibility baseline + unconditional old-glibc pinned-image smoke.
- **Versioning:** `polyorch` requirement semver; `schema` integer exact-match; four
  machine contracts versioned per D64 #11; `.polyorch-version` exact `X.Y.Z`; wrapper
  checks; no automatic config/lock migration (future explicit `polyorch migrate`).
- **Co-development:** local dev override while CI uses released pinned version; dev
  provenance marked `dev` with commit/dirty; never labeled release; old/new branches
  isolated by policy.

## Related Documents

- [`./01-contract.md`](./01-contract.md)
- [`./03-error-model.md`](./03-error-model.md)
- [`../architecture.md`](../architecture.md) §6, §9
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §4, §8
- [`../plans/next-gen-orchestrator/PLAN.md`](../plans/next-gen-orchestrator/PLAN.md) Phase 0-3
