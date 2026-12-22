# G1b Gate Evidence (2026-12-22)

Candidate commit: `0c60271`; source aggregate: `sha256:42a3f27269aa63eb90267740cd5c24499ffacc22f1e1511fd641679bb43c0b96`.

- `cargo test --workspace --locked`: 26 test binaries ok (config/core/lock/script/
  adapters/providers/CLI vertical, G1a review, release contract, T1B-4 contract suites).
- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --locked -- -D
  warnings`: pass.
- `bash scripts/check.sh --strict`: ok=38 skip=0 optional_skip=0 fail=0.
- `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}`: all PASS
  locally on 2026-12-22; system lane includes wrapper/release/old-glibc/release-smoke/
  bootstrap-matrix/clean-rootfs first-run+idempotent-rerun checks.
- Release gates: `check-release-metadata.py --self-test`, `check-release-credentials.py
  --release-gate`, `check-agentskit-boundary.py --release-gate`, `check-dco.py
  --range 8977541..HEAD`: pass.
- Release/wrapper negative proofs: checksum/malicious archive/locked-frozen dev
  override/tampered cache/offline/reverify/concurrent lock/signal cleanup; clean-tag and
  tag/Cargo/`.polyorch-version` mismatch; untracked/dev-override/dirty-submodule release
  rejection; smoke scripts reject tampered archive before extraction; DCO unsigned/
  mismatched/empty-range commits red; benchmark tampered baseline red; doctor missing
  manifest/plugin/non-executable pixi/non-0600 state dir red.
- Benchmark baseline: `benchmarks/baseline/` 100/1k/10k cold+warm records and
  `SHA256SUMS` verified by `tools/bench/harness.py --verify-baseline`.
- Compatibility baseline: `glibcMinimum=2.30`, no libstdc++ link; old-glibc pinned image
  smoke PASS and release minimal smoke image (no Rust/C/Python/Node/Lua) PASS.
- D71 rulings recorded: AgentsKit same-author MIT public distribution/archiving allowed
  (pack copies separate); solo-maintainer release credential policy with second-custodian
  and drill requirement removed.

Not claimed: GitHub-hosted CI green, remote push, or public v0.1.0 tag/publish. The
AgentsKit pin remains local-only under the user-approved carry policy.
