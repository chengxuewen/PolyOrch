# G0b Gate Evidence (2026-12-22)

Candidate code commit: `956ee32` (docs/evidence commit follows).
Schema/registry aggregate: `sha256:7f120cdb9a6fcbf3dcedd4a7514dffbdd7c335576e27f084e3a6ae4d224cb14f`; schema-freeze golden sha256: `sha256:e659e194f03af23888b0d22d7ee11197b68d356d213a3720b48eaf193adea89d`.

## Commands and results

- `bash scripts/check.sh --strict` -> ok=38 skip=0 optional_skip=0 fail=0.
- `python3 scripts/ci/check-schema-golden.py` -> ok (6 schemas, 82 fixtures, exact
  expected-errors 54/54 distinct, golden fresh; self-test stale golden/missing
  expectation/invalid-validates red).
- `python3 scripts/ci/check-diagnostics.py` -> ok (98 codes unique help, 98 sample
  objects schema-valid, coverage owner tasks in PLAN, Cargo/QuickJS/protocol version
  cross-checks, generated docs fresh, no ad-hoc codes; self-test stale doc/CLI version/
  contract drift/ad-hoc/sample gap red).
- `python3 scripts/ci/check-protocol-fixtures.py` -> ok (17 skeleton cases across four
  faces; self-test plants positive and negative violations).
- `python3 scripts/ci/validate-workspace-fixtures.py` -> ok (workspace-min CMake/Cargo/
  Pixi/JS static checks + negative config corpus 6/6 exact errors + benchmark schema/
  fixtures/semantics/placeholder; self-test plants all static-check mutations).
- `python3 tools/bench/harness.py --self-test` and `--placeholder` -> pass/schema-valid.
- `python3 scripts/ci/validate-schemas.py` -> ok (6 schema files, 82 fixtures, 7 JSON).
- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D
  warnings`, `cargo test --workspace --locked` -> pass (3 polyorch-config contract tests).

## Negative proofs

- protocol cases planted wrong positive version and wrong negative response -> red;
  all 17 negative cases assert exact error codes/behaviors.
- schema-golden planted stale golden hash, missing expectation, invalid fixture that
  validates -> red; schema constraints path/secret/pass_env/D64 fields planted invalid
  fixtures -> red with distinct exact errors.
- diagnostics planted stale doc, CLI version drift, contract golden drift, ad-hoc code,
  missing sample object -> red.
- workspace validator planted preset escape/not-under-build/inside-source, Cargo package
  mismatch, Pixi platform mismatch, JS forbidden/write-outside-outputs, benchmark
  repeats mismatch, negative-config expectation mismatch -> red.
