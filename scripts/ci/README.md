# PolyOrch CI and Local Lanes

Single local/CI entrypoint: `bash scripts/ci/run-lane.sh <fast|msrv|integration|security|system|perf>`.

Each lane reads `scripts/ci/lanes/<lane>.manifest`; an empty or missing expected-suite
manifest fails closed. The manifests are invoked directly by `.github/workflows/ci.yml`
(required checks: fast, msrv, integration, security, system) and
`.github/workflows/nightly.yml` (security/system extended + perf placeholder).

## Lane subjects

| Lane | Contract | Activated by |
|---|---|---|
| fast | fmt/clippy/test, schema/evidence/quarantine/workflow/license checks, governance `check.sh --strict` | T0A-7; draft schema validation T0A-5/T0B-1 |
| msrv | `cargo check --workspace --locked` on declared MSRV toolchain (`scripts/ci/run-msrv.sh`) | T0A-2/T0A-7 |
| integration | vertical fixture, contract/negative fixtures, CLI/query/event golden | T1A-11/T0B-4 |
| security | QuickJS ASan/UBSan/fuzz regression, fs/archive adversarial, redaction, plugin negative | T0A-4/T1A-5/T2A1-1 |
| system | bootstrap smoke, release/wrapper, old-glibc smoke, fresh-CI setup-pixi | T0A-3/T1B-1/T1B-2/T1B-4 |
| perf | benchmark harness placeholder -> baseline 100/1k/10k -> T3-9 same-context 1.5x regression comparison | T0B-4/T1B-3/T3-9 |

Lane prerequisites: Rust toolchain (rustup + pinned channel/MSRV), Python 3.8+, C compiler,
`timeout`, and (for `system` clean smoke) `bwrap` plus network access to the pinned
rustup/toolchain sources. Optional real-tool smoke: `scripts/ci/test-deps-real.sh [vcpkg|conan|all]`
exercises `examples/dependencies` default Pixi toolchain plus explicit system override,
managed `vcpkg`/`conan`, locked/frozen, doctor, and real SDK `pack`/`install` first/repeat/
modified/`--replace` lifecycle (not part of hermetic PR lanes; may use the network on first
run). Nightly workflow job `dependencies-real-nightly` installs pinned Pixi, materializes
the example Pixi environment, builds the CLI, and runs this smoke when tools/network are
available; a blocked local run is recorded honestly and never claimed as PASS.
Optional parallel jobserver smoke: `scripts/ci/test-parallel-real.sh [all|make|ninja-cmake|cargo] [--require-all] [--self-test]`
checks GNU Make/Ninja+CMake/Cargo real jobserver participation and upper/lower concurrency
bounds; `--self-test` is in the integration lane and the nightly workflow job
`parallel-build-real-nightly` materializes `scripts/ci/parallel-tools/pixi.toml` (committed
`pixi.lock`) and runs `all --require-all`. CI workloads run on the pinned `ubuntu-24.04` runner label with
`submodules: recursive` checkout; AgentsKit pin `bff8b60` is pushed to the configured
remote (2026-12-29) so fresh clones can fetch it (GitHub-hosted CI has not been run for
this tree; local lane evidence only; no CI-green claim).

## Pins and policy

`scripts/ci/pins.json` records pinned toolchains (`rust_toolchain` 1.100.1, `msrv` 1.85),
the pinned `rustup-init` version/SHA-256 (versioned archive URL), allowed non-floating
runner labels (`ubuntu-24.04`, `macos-14`, `windows-2022`) with explicit non-container
OS-image/toolchain pin records, the sanitizer compiler version allowlist and flags, and
the digest-pinned (reserved for T1B-1/T1B-2 old-glibc job)
`debian:bullseye-slim@sha256:...` Linux x64 old-glibc compatibility image. Container jobs
must pin image digests; non-container runners must use exact pinned labels plus toolchain
versions, never `-latest`. Third-party Actions are pinned by 40-hex commit SHA and
workflows keep least-privilege `permissions: contents: read`.

## Validators

- `scripts/ci/validate-schemas.py`: stdlib JSON-Schema subset validator over
  `schemas/*.schema.json` and `tests/fixtures/schema/<stem>/{valid,invalid}/*.json`.
- `scripts/ci/check-gate-evidence.py`: parses PLAN §14.4 ledger + §12 task tables/§12.10
  status ledger; rejects incomplete passed records or unchecked required tasks.
- `scripts/ci/check-quarantine.py`: validates `tests/quarantine.toml` entries
  (test, ruling, owner, expiry) and rejects expired/quarantined tests used as gate evidence.
- `scripts/ci/check-ci-workflows.py`: checks workflow permissions, pinned Actions SHAs,
  non-floating runner labels, container digest pins, and pins.json/toolchain consistency.
- `scripts/ci/check-tests-layout.py`: enforces `tests/{contract,fixtures,negative,golden}`
  plus `tests/quarantine.toml`.
- `scripts/ci/check-schema-golden.py`: expected-error golden + schema-freeze export check.
- `scripts/ci/check-diagnostics.py`: diagnostic registry/owner coverage/sample objects,
  contract version tables, generated registry/contract docs, ad-hoc code scan.
- `scripts/ci/check-protocol-fixtures.py`: four-face JSON-RPC skeleton fixture harness
  (pre-freeze; final protocol freeze at G2a1).
- `scripts/ci/validate-workspace-fixtures.py`: minimal workspace fixture, negative config
  corpus, benchmark protocol schema/fixtures/placeholder validation, and T3-0 metrics
  formula fixtures; `tools/bench/harness.py --self-test` covers baseline checksums and
  T3-9 regression/context comparison negative proofs.
- `scripts/ci/check-licenses.py`: dual license files + workspace license metadata
  (dependency license inventory is T1B-1).

All checks include `--self-test` planted-violation negative proofs in isolated temp dirs.
