# Dependency and Development Workflow

> Part of the [module reference](./00-overview.md). Target workflow for the next-generation
> replacement (D56-D65); Phase 0a foundation is in progress on branch `next`, implementation
> after G0b freeze.

## How a Project Uses PolyOrch

| Form | Mechanism | Use |
|---|---|---|
| Released CLI + workspace pin | `polyorch.toml` + portable `polyorch.lock` + optional `.polyorch-version` exact `X.Y.Z`; wrapper verifies checksum, secure-extracts into private cache atomically with lock, works offline, re-verifies cached binary before execution | Production / CI |
| Dev override (local) | `.polyorch.local.toml` (gitignored) `source = "../polyorch"`; precedence CLI `--source` > env `POLYORCH_DEV_SOURCE` > `.polyorch.local.toml` > `.polyorch-version` locked release | Local iteration; rejected under `--locked` and `--frozen` |
| Script / task execution | Embedded official Bellard QuickJS `2026-06-04` (`runtime = "js"`); built-in ops via TOML tasks/leaf CLI/JS host `polyorch.fs.*` + generated `.d.ts`; external native tools via adapters or `exec` | No external Python/Node/Lua orchestration runtime required |
| Environment | Explicit `[env.*]` single-provider binding (v1 Pixi typed manifest/lockfile/environment + explicit system non-hermetic); host-first PATH discovery recorded; Phase 2a-2 narrow managed store `pixi`/optional `uv`/pinned `vcpkg` bundle via explicit `polyorch tool install` (deps `tool = "managed"` auto-ensures in default mode) | Reproducible toolchains while native tools stay authoritative |
| Plugins | `[plugins.<id>]` explicit command/clean env/pass_env/secrets; lock/provenance logical identity + local digest verification; four-face JSON-RPC protocol Phase 2a-1 | Third-party adapters/providers; equal trust to project code |

- Fresh-CI prerequisites (D64 #13, updated by D82): release archives bundle pinned
  `pixi` beside `polyorch`; project environments materialize tools on demand from
  committed `pixi.toml`/`pixi.lock` during default/`--locked` into pixi's cache/
  `.pixi/envs`; `plan`/`--dry-run`/`--frozen` stay read-only and `polyorch env install`
  prewarms. `doctor` reports bundled/host pixi status and checks bound-env tools with fix
  hints; development trees/CI may pin the official setup-pixi action, while native
  manifests/locks remain authoritative (C2 sources in DESIGN §11); the explicit managed
  store stays narrow (pixi/optional uv).
- Release trust: v1 checksums are integrity-only (not publisher authentication); Phase
  2a-2 adds GitHub Immutable Releases + Artifact Attestations and package channels one at a
  time on demand with documented ownership/rollback (D61/R3). Third-party notices incl.
  QuickJS MIT and bundled Pixi BSD-3-Clause shipped/checked; old-glibc smoke
  unconditional pinned image.
- Downloads happen only through declared pixi/conda environment materialization
  (default/`--locked`) or explicit `polyorch tool install`; `--frozen` verifies existing
  locked tools/digests with no network/install/env writes.
- No toolchain Bundle/CAS/Bundle export/import in v1; Phase 3 trigger candidates (D62/S2).

## Contributor Bootstrap (D65)

- **Split:** released-binary users need no Rust/C compiler/bootstrap; `polyorch init`
  creates a v1-valid project template and `polyorch doctor` checks project prerequisites;
  neither does repository setup. New-line repo-root `bootstrap.sh` is the sole contributor
  entry for v1 Linux x64 (no `.bat`/`.ps1` until Windows CI in Phase 2c); old-line
  governance/pixi `bootstrap.sh` is not carried.
- **CLI/help contract:** `-h`/`--help` side-effect-free (no network/tool checks), English
  usage with side effects/env/exit codes, exit 0; unknown argument exit 2; prerequisite/
  build failure exit 1. Flags: `--mirror cn`, `--release`, `--install-compiler`,
  `--no-install-compiler`, `-h`/`--help`. Default flow: OS/arch -> compiler probe/install
  -> rustup/toolchain -> `cargo build --locked` -> print binary/next steps; idempotent.
- **A+ compiler:** honor `CC` then `cc`/`gcc`/`clang` with compile+link probe; existing
  virtual env (Dev Container/Nix/Pixi) used without install. Missing: per-distro package
  command hint, interactive `[Y/n]` default Y via root/sudo and re-probe; non-interactive
  default no mutation + exit 1; `--install-compiler` unattended; `--no-install-compiler`
  forbids writes. Only missing package; no system upgrade/shell rc/PATH/Cargo-config
  writes/existing compiler overwrite/`curl|sh` compiler. Dev Container optional
  zero-host-change docs; no built-in Zig/Pixi/Nix default (future Zig explicit option +
  new ruling).
- **Rust/mirrors:** committed `rust-toolchain.toml` exact stable pin + rustfmt/clippy +
  minimal, committed `Cargo.lock`, workspace `rust-version` MSRV + CI MSRV job; pinned
  `rustup-init` version+SHA-256 from `RUSTUP_UPDATE_ROOT`, verify then install with
  `--no-modify-path`; no shell rc edits; product build needs no npm/pip/Pixi/Python.
  `--mirror cn` invocation-scoped TUNA rustup + RsProxy sparse crates via temporary
  Cargo config; no user/repo Cargo/shell config writes; OS mirrors system-owned; no auto
  mirror. Repo bootstrap is dev tooling, separate from runtime `--frozen`/D62-S5.
- **Testing:** clean-container first/rerun, `-h`/bad args, missing/broken compiler,
  interactive/flag/no-install paths, existing CC/virtual-env skip, SHA-256 mismatch,
  command/env write guards, mirror non-persistence (see DESIGN §9 and PLAN DoD).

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

- **Branch topology (D61/R1, LR1, LR2):** replacement work lives on long-lived branch
  `next`; history/governance assets preserved; old product tree removed on the new branch
  and remains only on the old line (maintenance-only for the ruled 90-day post-v0.1.0
  window, then archive/freeze; manual migration guide; no compatibility layer).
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
