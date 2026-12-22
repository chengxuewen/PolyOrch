# Onboarding, Fresh CI, Dev Container, and Package-Manager Matrix

This page covers contributor and CI onboarding for the new-line Rust CLI. Product
commands are owned by [`./cli.md`](./cli.md); the contributor bootstrap is
`./../../bootstrap.sh` (D65).

## Fresh CI prerequisites

PolyOrch v1 does not download project toolchains. A fresh CI job must provide:

- CMake presets + Ninja and the native toolchain for the workspace targets;
- Cargo/Rust for Cargo targets (or through the project's Pixi environment);
- `pixi` on PATH via the official `prefix-dev/setup-pixi` GitHub Action, pinned by a
  40-hex commit SHA in workflow YAML (pin value owned by CI triage; see primary source
  https://github.com/prefix-dev/setup-pixi). Do not use floating tags; record any
  action-pin update in CI review.
- the pinned PolyOrch release binary via `tools/polyorch` wrapper with `.polyorch-version`
  or a dev override for source builds.

Example step shape (pin the SHA in the real workflow):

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
