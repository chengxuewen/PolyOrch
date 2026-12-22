# G2a1 Gate Evidence (2026-12-22)

Candidate commit: `fb6dca4`; source aggregate:
`sha256:367d13028f731cbf5b72dcd8c25fca55c3fba83a15b31b336887191a0a33f4bd`
(`git archive fb6dca4 | sha256sum`).

- `cargo test --workspace --locked`: 27 test binaries ok, including 16 core plugin
  contract tests (`crates/polyorch-core/src/plugin.rs`) and CLI plugin lock/trust/plan/
  release-guard contracts (`crates/polyorch-cli/tests/t2a1_plugins.rs`).
- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --locked -- -D
  warnings`: pass.
- `bash scripts/check.sh --strict`: ok=38 skip=0 optional_skip=0 fail=0.
- `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}`: all PASS
  locally on 2026-12-22; system lane includes wrapper/release/old-glibc/release-smoke/
  bootstrap-matrix/clean-rootfs first-run + idempotent-rerun checks.
- Protocol freeze: `python3 scripts/ci/check-protocol-fixtures.py --self-test` and
  `--` -> ok (23 frozen cases, four faces); tables/cases frozen in
  `tests/contract/protocol/{tables,cases}.json`.
- Schema/query contract: `python3 scripts/ci/validate-schemas.py` -> ok (6 schema files,
  83 fixtures, 7 JSON files); `check-schema-golden.py` fresh; plan `plugins` boundary
  added to `schemas/query.schema.json` with valid fixture and emitted-envelope validation
  test. `check-doc-examples.py`, `check-conventions.py`, `context-budget-check.py`, and
  `agents-cli.py check` pass.
- T2A1-1 implementation covered: four-face positive lifecycle/all methods/events;
  batch/reverse/pre-init/version/malformed/UTF-8/embedded-newline/oversize/timeout/
  crash/EOF/cancel-race/cancel-ignore post-shutdown/error mapping/pluginCode;
  clean-env ambient exclusion, PATH/no-shell/no-download rejection; secret allowlist/
  missing-secret/error scalar redaction; bounded 16 MiB reader, 4096 event buffer,
  256 read queue, >1 MiB stderr drain/capture/redaction; shutdown error/null/EOF/timeout/
  nonzero-exit validation; event correlation and allowlists dropping nested spoofed/
  authoritative fields; artifact locator confinement and core digest recomputation;
  process-tree kill on timeout/crash/cancel/EOF before returning; plugin lock logical
  identity + local-state executable digest; locked/frozen digest/local-state/commandDigest
  rejection without rewrite; release-guard executable tracking; plan/`--dry-run`
  code-execution boundary with no plugin launch.
- Negative/planted proofs: Python fixture self-test planted wrong version/explicit
  negative branch -> red; core plugin tests drive failing framing/lifecycle/event/
  digest/process cases through `PluginClient` -> red if guards removed; CLI tests
  tampered/missing local-state, executable bytes, commandDigest, marker-writing plan
  plugin, and modified tracked executable -> red; schema golden/doc gates -> stale/
  mismatch -> red.

Not claimed: remote push, GitHub-hosted CI green, or public release. The AgentsKit pin
remains local-only under the approved carry policy.
