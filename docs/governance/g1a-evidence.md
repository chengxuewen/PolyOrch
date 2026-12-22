# G1a Gate Evidence (2026-12-22)

Candidate commit: `85279d6`; source aggregate: `sha256:6b3bdbc5547d357f5180479194e01f3e42618c82dde4bbd57b24d61a212d155e`.

- `cargo test --workspace --locked` -> 24 test binaries ok (vertical fixture + 10 g1a
  review tests + config/core/lock/script/adapters/providers suites).
- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D
  warnings` -> pass.
- `bash scripts/check.sh --strict` -> ok=38 skip=0 optional_skip=0 fail=0.
- `bash scripts/ci/run-lane.sh integration` -> PASS; fast/msrv/security/perf PASS;
  system lane (pinned-image clean-rootfs smoke) previously PASS.
- Negative/planted coverage: invalid config/lock drift/whitespace invariance, frozen
  system/validation/skip ordering, fake pixi missing/corrupt/materialization, native
  manifest drift, missing tool, script timeout, cancel, env precedence/redaction,
  query JSON envelopes, leaf fs exclude, release guard/dirty/dev override, archive
  rollback, JS fs symlink/replace/escape, scheduler backpressure/deadlock.
