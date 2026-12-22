# G2a2 Gate Evidence (2026-12-22)

Candidate commit: `8b26f1a`; source aggregate:
`sha256:63e127cb9e5cfffe599ca633fb420a46cd9ca7eb9088790a8ef4ffaced829f4d`
(`git archive 8b26f1a | sha256sum`).

- `cargo test --workspace --locked`: 37 test binaries ok, including Phase 2a-2 provider,
  execution, tool-store, scheduler, exporter, MCP, migrate, and attestation suites.
- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --locked -- -D
  warnings`: pass (pre-existing workspace manifest warning only).
- `bash scripts/check.sh --strict`: ok=38 skip=0 optional_skip=0 fail=0.
- `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}`: all six PASS
  locally on 2026-12-22 (system lane includes pinned clean-container first-run/idempotent
  rerun checks).
- Schema/diagnostic/contract gates: `validate-schemas.py` -> 6 schemas/83 fixtures/7 JSON;
  `check-schema-golden.py` fresh; `check-diagnostics.py` -> 119 codes with coverage/samples/
  docs fresh; `check-protocol-fixtures.py` -> 23 frozen cases; `check-doc-examples.py`,
  `check-conventions.py`, `check-gate-evidence.py`, `agents-cli.py check` pass.
- T2A2-1 vcpkg/Conan providers: typed deps binding fields, native-manifest/lock-authoritative
  probe, clean-env materialization, frozen verify-only, contribution merge/conflict,
  `CMAKE_TOOLCHAIN_FILE`/`CMAKE_PREFIX_PATH` handoff, missing-tool/no-fallback, credential/
  PATH isolation, native-file mutation checks; fixtures + provider/CLI tests.
- T2A2-2 Docker/Podman execution provider: digest-pinned image, explicit UID/GID/network/
  mounts, UID/owner mismatch diagnostic, protected read-only paths, workspace same-path
  mount, host-side copy/link, frozen verify-only `image inspect` no pull/network, clean
  runtime env; provider/CLI tests.
- T2A2-3 narrow managed tool store: pinned pixi 0.87.0/uv 0.14.0 linux-x64 catalog with
  official URLs + verified SHA-256; explicit install/list/verify/remove; private 0700 cache,
  flock/stale-lock recovery, digest verify, allowlisted archive extraction, mirror digest
  match, frozen/locked mutation rejection, offline verify; unit + CLI tests. Explicit-scope
  docs clarify providers remain host PATH in Phase 2a-2; no implicit managed selection.
- T2A2-4 parallel scheduler: bounded `--jobs` 1..=256, TokenPool, GNU Make FIFO jobserver
  server/client with acquire/return and env export (`MAKEFLAGS`, `CARGO_BUILD_JOBS`,
  `CMAKE_BUILD_PARALLEL_LEVEL`), conflict serialization (exclusive/unknown outputs/resource/
  output/glob/nesting), fail-fast sibling cancellation/process-tree cleanup, `--keep-going`
  independent continuation/dependent skip, completed-sibling event/counts/provenance,
  per-task log isolation, bounded queues, signal cancellation; core + CLI tests.
- T2A2-5 trusted release attestations: tag-triggered protected `release` workflow with
  scoped `contents: write`, `attestations: write`, `id-token: write`; pinned
  `actions/attest-build-provenance@4d10147...` (v4.2.2); fail-closed offline bundle adapter
  enforcing in-toto Statement v1 + SLSA provenance v1, artifact digest, repository/workflow
  identity, trusted root, delegated Sigstore verify via pinned `gh` flags; wrapper optional
  `--verify-attestation`/`--print-attestation` without hard `gh` dependency; Docker buildx
  digest/provenance/SBOM checker; primary sources recorded in
  `docs/governance/attestation-verification.md` and DESIGN §11.
- T2A2-6 Conda EnvironmentProvider: typed binding, native environment.yml + optional
  lockfile identity, probe/materialize/clean env/frozen verify, snapshot mutation checks,
  safe environment name validation, contribution handoff; provider/CLI tests.
- T2A2-7 additive CI exporters: SARIF 2.1.0 diagnostics and JUnit XML task reports under
  runDir, documented mappings, schema-validated tool/migrate/plan envelopes, NDJSON remains
  canonical; unit/CLI mapping tests.
- T2A2-8 MCP stdio server adapter: protocol 2026-07-28 initialize/ping/tools/list/
  tools/call over read-only stable query envelopes, standard JSON-RPC errors, no duplicate
  execution engine, no subprocess/credential ownership (doctor version probes disabled),
  canary test proves no tool spawn; schema validation tests.
- T2A2-9 explicit `polyorch migrate`: empty version dispatch table exposed in `schema --json`,
  explicit no-op/unknown/refused paths with no file writes/auto-edit, schema-validated query
  envelope tests.
- Negative/planted proofs: provider/exec/CLI tests plant missing tools, bad digests, mount/
  UID escapes, native-file mutation, frozen materialization, tampered manifests/locks ->
  red; tool-store tests plant digest/mirror mismatch, malicious tar entries, unsafe cache
  perms/symlink, concurrent/stale lock, tampered cached exe -> red; scheduler core/CLI tests
  plant conflicts, fail-fast sibling, keep-going dependent, jobserver token hold, bounded
  jobs -> red; attestation self-tests/test wrapper plant tampered artifact/signature, wrong
  repo/workflow, wrong predicate, missing bundle/root/verifier -> red; exporter/MCP/migrate
  tests plant malformed JSON/batch/unknown tool/unknown migrate/format -> red.

Not claimed: remote push, GitHub-hosted CI green, public v0.1.0 release, live GitHub/Sigstore
attestation verification (tests use a fake `gh` boundary; real verify requires `gh`), real
Docker buildx image build (checker self-tests only), or real network managed-tool download
(mechanics tested with local file archives; catalog digests verified against upstream
checksum files by fresh review). AgentsKit pin remains local-only under the approved carry
policy.
