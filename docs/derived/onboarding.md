# Onboarding, Fresh CI, Dev Container, and Package-Manager Matrix

This page covers contributor and CI onboarding for the new-line Rust CLI. Product
commands are owned by [`./cli.md`](./cli.md); the contributor bootstrap is
`./../../bootstrap.sh` (D65).

## Fresh CI prerequisites

After building the product binary, the repository front door provides short self-host
entry points (`./polyorch.sh cli -h` and `./polyorch.sh tui -h` show static wrapper help).
To try the public five-stack tutorial workspace from a fresh checkout, run the read-only
query `./polyorch.sh cli --manifest examples/tutorial/polyorch.toml plan target:rust --json`
and follow [`../tutorials.md`](../tutorials.md); the repository-root dogfood manifest can
be inspected with `./polyorch.sh cli plan target:self --json` (or
`polyorch --manifest polyorch.toml plan target:self --json` with a released binary).

Released PolyOrch binaries need no host project toolchains: release archives bundle the
pinned `pixi` executable beside `polyorch` (sibling wins over host PATH; host PATH remains
a development-tree fallback), and project environments declared in `polyorch.toml`
materialize on demand from committed `pixi.toml`/`pixi.lock` during default/`--locked`
execution (`plan`/`--dry-run`/`--frozen` stay read-only; `polyorch env install` prewarms).
A fresh CI job must provide:

- the pinned PolyOrch release binary via `tools/polyorch` wrapper with `.polyorch-version`
  or a dev override for source builds;
- for development trees or explicit host setup, `pixi` on PATH via the official
  `prefix-dev/setup-pixi` GitHub Action, pinned by a 40-hex commit SHA in workflow YAML
  (pin value owned by CI triage; see primary source
  https://github.com/prefix-dev/setup-pixi). Do not use floating tags; record any
  action-pin update in CI review. Release archives use the bundled pixi instead;
- whatever tools the workspace's selected environment declares; native manifests/locks
  remain authoritative, and tools not declared there must be added explicitly (or an
  explicit `system` binding opted in).

Example dev-tree step shape (pin the SHA in the real workflow):

```yaml
- uses: prefix-dev/setup-pixi@<40-hex-commit-sha>
  with:
    pixi-version: <pinned-version>
```

The release workflow builds and smokes the archive in the pinned compatibility image
digest recorded in `scripts/ci/pins.json` (`build_image.ref`), and runs the
unconditional old-glibc smoke plus the minimal smoke image without Rust/C/Python/Node/Lua.

## Contributor bootstrap and mirror persistence

`./bootstrap.sh --mirror cn` applies the TUNA/RsProxy mirror only to that invocation via
environment variables/temporary Cargo config; it **does not persist** mirror settings or
write `~/.cargo/config`, shell rc files, or repository Cargo config. To use a mirror
permanently, configure Cargo/rustup yourself; never commit credentials or mirror
indirection to the repository. `bootstrap.sh --help` performs no tool checks or writes.

## Optional Dev Container

An optional Dev Container is documented for contributor convenience only; it is not a
product dependency. Use a digest-pinned base image and install the pinned toolchain via
`./bootstrap.sh` (or a digest-pinned Rust feature). Exact devcontainer image digest and
feature pin values are **TBD** until the CI owner records them; do not write a floating
image tag. Released-binary users do not need a Dev Container.

## Package-manager matrix

`bootstrap.sh` supports these distro package managers when no C compiler is present:

| Manager | Exact package command | Matrix evidence |
|---|---|---|
| apt-get | `apt-get install -y build-essential` | `scripts/ci/clean-container-smoke.sh` (pinned Debian bullseye image, first run + idempotent rerun) |
| dnf | `dnf install -y gcc` | `scripts/ci/test-bootstrap-matrix.sh` (clean `env -i` root/sudo cases) |
| yum | `yum install -y gcc` | `scripts/ci/test-bootstrap-matrix.sh` |
| pacman | `pacman -S --noconfirm gcc` | `scripts/ci/test-bootstrap-matrix.sh` |
| apk | `apk add --no-cache build-base` | `scripts/ci/test-bootstrap-matrix.sh` |
| zypper | `zypper install -y gcc` | `scripts/ci/test-bootstrap-matrix.sh` |

Non-interactive runs never mutate the system without `--install-compiler`;
`--no-install-compiler` forbids writes and prints the exact command. Existing `CC`,
`cc`/`gcc`/`clang`, and virtual-env compilers are reused without package installs.

## Optional Release Attestation Verify/Print (Phase 2a-2)

The wrapper is optional for attribution checks and keeps no hard `gh` dependency for
normal execution (`tools/polyorch <command>` still works with only POSIX shell, curl/wget,
tar, sha256sum, and flock). To verify a GitHub Artifact Attestation offline bundle with a
trusted root and an already-downloaded release archive:

```text
tools/polyorch --verify-attestation <archive> --bundle <bundle.json> \
  --trusted-root <trusted_root.json> --repository <owner/repo> \
  --workflow .github/workflows/release.yml
tools/polyorch --print-attestation <archive> --bundle <bundle.json> \
  --trusted-root <trusted_root.json> --repository <owner/repo> \
  --workflow .github/workflows/release.yml
```

The verifier adapter (`scripts/ci/verify-attestation.py`) checks bundle JSON, in-toto/SLSA
subject sha256, repository/workflow identity, and trusted-root presence locally, then
fail-closed delegates Sigstore chain verification to `gh attestation verify` with
`--bundle` and `--custom-trusted-root` (no custom crypto implementation). If `gh` is
absent, the optional check fails with `POLYORCH_ATTESTATION_VERIFIER_MISSING`; core
wrapper execution is unaffected. `--print-attestation` prints bundle metadata without
claiming cryptographic verification (`verified: false`, `printedOnly: true`). Signing
workflow: tag-triggered `.github/workflows/release.yml` under the protected `release`
environment with scoped `contents: write`, `attestations: write`, and `id-token: write`,
pinned `actions/attest-build-provenance@4d10147...` (v4.2.2), and immutable-release
repository setting; SHA-256 remains integrity-only and attestations/immutable releases
provide publisher authenticity.

