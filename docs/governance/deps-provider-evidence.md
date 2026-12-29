# Dependency Provider Hardening Evidence (2026-12-24)

> Note: `examples/cpp-deps` was later renamed to `examples/dependencies/`; commands below preserve the original path.

> Scope: Phase 2a-2 vcpkg/Conan follow-up hardening on branch `next`
> (binding-scoped prefixes, real vcpkg triplet CMake prefix, real-tool smoke).
> Candidate commit: `2c180a4` (`fix(deps): isolate bindings and harden vcpkg triplet prefix`).
> No push, public release, or remote CI claim.

## Changes

- **Binding-scoped local prefixes:** `VcpkgProvider` and `ConanProvider` now require the
  configured `[deps.<id>]` binding id and materialize under
  `.polyorch/deps/<provider>/<binding-id>` (`dependency_prefix_rel`). CLI
  `process_dependencies` uses the same helper, so multiple vcpkg or Conan bindings cannot
  share installed state. Added CLI test `multiple_vcpkg_bindings_use_distinct_prefixes_and_env`
  (two vcpkg bindings `a`/`b`, distinct `VCPKG_INSTALLED_DIR`, cwd/install roots, lock ids).
- **vcpkg effective triplet CMake prefix:** vcpkg manifest mode installs packages under
  `<binding-root>/<triplet>/` (confirmed with real vcpkg 2026-11-30: `fmt` headers/libs
  under `.polyorch/deps/vcpkg/fmt/x64-linux`). The provider now always passes
  `--triplet=<effective>` (configured triplet or canonical platform default) and exposes
  the triplet directory as its `Prefix`/`CMAKE_PREFIX_PATH` contribution while keeping
  `VCPKG_INSTALLED_DIR` at the binding root. Previously CMake received the binding root
  and `find_package(fmt CONFIG REQUIRED)` failed.
- **Real example + smoke:** `examples/cpp-deps/` binds vcpkg (`fmt`) and Conan (`zlib`
  lock/profile/generators) to CMake targets; `scripts/ci/test-deps-real.sh` runs both
  default and `--locked` builds against real tools.

## Real-tool evidence

Tools used locally (outside repo; `/tmp/opencode`):

- Conan `2.32.0` (uv venv from PyPI)
- vcpkg `2026-11-30-43a535d19973ad34883828ded8ccac274e6905ed` (shallow upstream clone,
  `bootstrap-vcpkg.sh -disableMetrics`)
- `cmake 4.5.1`, `ninja 1.13.2`, conda-forge `gcc`/`c++ 15.3.0` from
  `examples/tutorial/.pixi/envs/default`

Command:

```bash
PATH="examples/tutorial/.pixi/envs/default/bin:/tmp/opencode/vcpkg:/tmp/opencode/conan-venv/bin:$PATH" \
HOME=/tmp/opencode/home-conan \
VCPKG_BIN=/tmp/opencode/vcpkg/vcpkg CONAN_BIN=/tmp/opencode/conan-venv/bin/conan \
bash scripts/ci/test-deps-real.sh
```

Result: `test-deps-real: PASS (vcpkg fmt + Conan zlib CMake builds, distinct binding
prefixes, locked rerun)`. The script verifies:

- vcpkg installs `fmt` under `.polyorch/deps/vcpkg/fmt/x64-linux`; CMake builds and runs
  `cpp_vcpkg_smoke` printing `vcpkg-fmt-ok`
- Conan materializes `.polyorch/deps/conan/zlib/` incl. `conan_toolchain.cmake`; CMake
  builds and runs `cpp_conan_smoke` printing `conan-zlib-ok 1.3.1`
- Both targets pass a `--locked` rerun with system env provider allowed
  (`--frozen` is intentionally rejected for `provider = "system"`; frozen provider
  behavior remains covered by deterministic fake-tool tests).

## Negative proofs (plant -> red -> restore -> green)

| Mutation | Command | Result |
|---|---|---|
| Drop binding id from `dependency_prefix_rel` | `cargo test --locked -p polyorch-cli --test t2a2_deps multiple_vcpkg_bindings_use_distinct_prefixes_and_env -- --test-threads=1` | rc=101 red |
| Drop triplet suffix from vcpkg `Prefix` contribution | `cargo test --locked -p polyorch-providers --test dependency_providers vcpkg_probe_is_read_only_no_manifest_transcription -- --test-threads=1` | rc=101 red, then rc=0 green after restore |

## Gate results

- `cargo fmt --all -- --check`: rc=0
- `cargo clippy --workspace --all-targets --locked -- -D warnings`: rc=0
- `cargo test --workspace --locked`: 50 groups, 600 passed, 0 failed, 0 ignored
- `python3 scripts/ci/check-diagnostics.py`: 123 codes fresh
- `python3 scripts/ci/check-schema-golden.py`: ok
- `python3 scripts/ci/check-doc-examples.py`: ok
- `bash scripts/check.sh --strict`: 37/38; only `gate-i18n` fails due local generated
  `examples/tutorial/.polyorch/build/.../pygments` CJK files (pre-existing ignored build
  artifact, unrelated to this change)
- `bash scripts/ci/test-deps-real.sh` (real tools above): PASS

Not claimed: real vcpkg/Conan `--frozen` execution, macOS/Windows provider behavior,
or hermetic/offline first-run materialization in CI lanes. The optional real smoke is not
wired into the hermetic lanes and may use the network on first run.
