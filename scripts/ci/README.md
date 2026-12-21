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
| perf | benchmark harness placeholder -> baseline 100/1k/10k | T0B-4/T1B-3 |

## Pins and policy

`scripts/ci/pins.json` records pinned toolchains (`rust_toolchain` 1.100.1, `msrv` 1.85),
the pinned `rustup-init` version/SHA-256, allowed non-floating runner labels
(`ubuntu-24.04`, `macos-14`, `windows-2022`), and the digest-pinned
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
- `scripts/ci/check-licenses.py`: dual license files + workspace license metadata.

All checks include `--self-test` planted-violation negative proofs in isolated temp dirs.
