# G2b Gate Evidence (2026-12-22)

Candidate commit: `272ea76`; source aggregate:
`sha256:c298d2f28e54e3a95b552eb6cd6934294442be1eac05dbfd6c59a9a3d2258aac`
(`git archive 272ea76 | sha256sum`).

- `cargo test --workspace --locked`: 42 test binaries ok, including new
  `language_adapters` (6 tests), `t2b_adapters`, `t2b_tui`, `t2c_ide`,
  `t2c_platform` (3 tests), config prerequisite tests, core platform/ELF tests.
- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --locked --
  -D warnings`: pass (pre-existing workspace manifest warning only).
- `bash scripts/check.sh --strict`: ok=38 skip=0 optional_skip=0 fail=0.
- `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}`: all six PASS
  locally on 2026-12-22 (system lane includes pinned clean-container smoke; security lane
  includes QuickJS/protocol/attestation checks).
- Schema/diagnostic/contract gates: `validate-schemas.py` -> 6 schemas/85 fixtures/7 JSON;
  `check-schema-golden.py` fresh; `check-diagnostics.py` -> 122 codes with coverage/
  samples/docs fresh; `check-protocol-fixtures.py` -> 23 frozen cases; `check-doc-examples.py`,
  `check-conventions.py`, `check-gate-evidence.py`, `agents-cli.py check` pass.
- **T2B-1..T2B-7 language adapters:** added `python`, `node`, `dotnet`, `gradle`,
  `flutter`, `swiftpm`, `colcon` adapters in `crates/polyorch-adapters/src/language.rs`
  with normative capability cards, typed native selectors, static read-only probes,
  clean-env native command plans/execution, locked/frozen flags and native lock
  validation, workspace-relative artifacts/cache, clean-env credential isolation,
  secret redaction, cancellation/timeout process-tree cleanup, and CLI lock/doctor/
  provenance wiring. Real native fixture projects live in `tests/fixtures/languages/`
  (`pyproject.toml`+`uv.lock`, pnpm workspace + authentic lock importers,
  `.csproj`+`packages.lock.json`, Gradle settings/build+authentic `empty=` lockfile,
  Flutter pubspec/lock, SwiftPM Package.swift/Package.resolved, Colcon package.xml/
  colcon.meta). Contract/negative tests: `language_adapters.rs`, `t2b_adapters.rs`.
  Commands: `uv build --wheel/--sdist --out-dir` with `--locked/--frozen --offline`
  and `uv run ... --no-sync`; pnpm workspace run/test/pack; dotnet build/test/pack/clean/
  run with `-c/-f/--no-restore`; Gradle wrapper/tasks with `-PpolyorchBuildDir` and
  `--offline`; Flutter build/test/clean/run with `--no-pub`; SwiftPM build/test/run with
  `--scratch-path` and resolver flags before positionals; Colcon `--log-base` before
  build/test with base paths/build/install bases.
- **T2B-9 TUI thin client:** `polyorch tui` line-oriented read-only dashboard over
  `query_data` stable query contracts (`schema/list/graph/plan/describe/doctor/artifacts/
  explain/dependents/help/quit`), rejects execution/unknown commands, no duplicate engine,
  no credential reads, doctor subprocess probes disabled, no workspace writes; smoke test
  `crates/polyorch-cli/tests/t2b_tui.rs`.
- **T2B-8/T2B-10 LR7 deferrals:** explicit user rulings recorded in
  `docs/governance/lr7-deferrals.md`: no demand records for LuaRocks/Xrepo or
  demand-backed release channels, so both are deferred with no speculative adapter/channel
  surface added. Secret scan:
  `grep -nEi '(sk-[A-Za-z0-9]{20,}|api[_-]?key[[:space:]]*=|password[[:space:]]*=|BEGIN (RSA|OPENSSH|EC) PRIVATE KEY)' docs/governance/lr7-deferrals.md`
  -> no matches (PASS); no credential/secret values in records; PLAN §12.10 annotations
  reference the record; no rollback needed because no surface changed.
- **Phase 2c local scope (not G2c pass):** structured target/task prerequisites schema/
  validation, host probe, ELF verneed/verdef/e_machine checks, pre-execution exit 2/3
  matrix, doctor diagnostics, and T2C-4 read-only `polyorch ide` CLI/JSON adapter; details
  in `docs/governance/t2c-local-evidence.md`. Platform CI runners Linux arm64/macOS/Windows
  remain deferred pending named owner/cost; G2c remains pending.
- Negative/planted proofs: adapter tests plant missing tools, bad lock formats, Python/
  Node wrong project/workspace lock identity, wrong selector/framework/target, native
  nonzero failure, cancellation/timeout process-tree kill, ambient credential env leak,
  secret output redaction, fake-tool artifact creation; CLI tests plant native lock digest
  mutation (Python/Gradle) under frozen -> `POLYORCH_LOCK_INPUT_DIGEST_MISMATCH`,
  missing uv tool -> `POLYORCH_ADAPTER_NATIVE_RUN_FAILED`, TUI/IDE unknown/execute
  commands and missing selectors -> exit 2; platform tests plant mismatched
  libc/glibc/kernel/distro, cross-arch ELF, non-ELF binary with ELF prerequisites,
  derived GLIBC_2.99 above explicit lower declaration, unknown libc -> red; T2C exit
  matrix verifies incompatible host exit 2 before marker/lock, `requires_host`/host
  slice exit 3, unknown platform exit 2.

Not claimed: remote push, GitHub-hosted CI green, public v0.1.0 release, real native
language toolchain execution (uv/pnpm/dotnet/gradle/flutter/swift/colcon are absent on
the host; tests use authentic fixture files with a fake native-tool command boundary plus
primary CLI docs/source verification), platform runner ownership/cost or Linux arm64/
macOS/Windows platform support, or Phase 3 features.
