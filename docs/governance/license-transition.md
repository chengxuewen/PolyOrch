# License Transition Note (LR5)

PolyOrch's new-line Rust workspace and release artifacts are dual-licensed under
**MIT OR Apache-2.0** (`LICENSE-MIT`, `LICENSE-APACHE`, workspace metadata in `Cargo.toml`,
verified by `scripts/ci/check-licenses.py`). The repository keeps a combined `LICENSE`
file with the Apache-2.0 text for historical continuity.

- Contributors license new contributions under MIT OR Apache-2.0 and certify the
  Developer Certificate of Origin (DCO 1.1) with `Signed-off-by` trailers. No CLA is
  adopted (LR5); enforcement starts at the cutoff recorded in `./dco.json` without
  rewriting history.
- The old-line CMake maintenance content retains its original attribution and notices
  while it remains in the maintenance window; migration to the replacement branch is
  described in `../derived/migration.md`.
- Vendored third-party content keeps its own license: QuickJS `2026-06-04` is MIT and
  reproduced in `THIRD_PARTY_NOTICES`; the Rust dependency license inventory lives in
  `./dependency-license-manifest.json` and is checked against a permissive allowlist.
- Release archives include `LICENSE`, `LICENSE-MIT`, `LICENSE-APACHE`,
  `THIRD_PARTY_NOTICES`, and the dependency license manifest; `check-release-metadata.py`
  fails closed when required notices/files are missing.
- AgentsKit governance tooling is MIT-licensed by the same author (user adjudication
  2026-12-22, D71); public distribution and archiving are allowed. Opt-in pack/template
  copies remain blocked until a separate ruling (see `./agentskit-status.json`).
