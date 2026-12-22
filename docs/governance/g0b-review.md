# G0b Gate Review Record

Date: 2026-12-22
Range: `5a51255..956ee32` on branch `next` (T0B-1..T0B-4).

## Round 1 — bounded expert panel

Three fresh-context reviewer roles (correctness+contract, evidence+test/operations,
security/supply-chain) reviewed the Phase 0b freeze range. Blocking findings:

- protocol fixture harness returned inside `finally` (passing vacuous cases) and fake
  plugin fault modes fired during initialize; negative cases did not assert declared
  error codes; self-test planted only positive violations;
- task paths accepted absolute/`..` escapes; D64 #4 fields lacked valid/invalid fixture
  proof; oneOf errors were generic/truncated and expected-error mapping was largely
  vacuous; expected-error hash was not in the golden;
- diagnostics coverage manifest was circular, help text was boilerplate, ad-hoc regex
  overbroad, version cross-checks incomplete; query/event object goldens missing;
- schema-golden self-test was tautological; workspace fixture preset escaped workspace;
  static CMake/Cargo/Pixi/JS validation shallow; benchmark fixture carried a stray key;
- historical G0a fixture count drifted to T0B values; external protocol fixture cases
  not wired into the security lane.

## Remediation

Fixes in `fb1d616`, `b1f176a`, `956ee32`: fail-closed protocol harness with exact
negative assertions + planted positive/negative self-tests; fake plugin fault scoping
and request-id echo; task path/secret/pass_env patterns + D64 field and negative
fixtures; oneOf detailed branch diagnostics with all branches included and exact
expected-error golden (54 invalid fixtures, 54 distinct exact error strings); golden
includes expected-errors and benchmark schema hashes; diagnostics unique per-code help,
98 sample objects validated against schema, coverage manifest mapping every code to a
valid PLAN owner task + sample test, Cargo/QuickJS/protocol cross-checks, area-qualified
ad-hoc scan; generated registry/contract docs fresh; query/event golden objects added;
schema-golden real temp-copy red tests; workspace-min preset corrected under
`.polyorch/build` with static CMake/Cargo/Pixi/JS checks and planted-mutation self-tests
covering every static check; benchmark fixture cleanup, expected-error map, semantic
checks (repeats==measurements, zero placeholder measurements), clean harness errors;
lock/provenance plugin identity fields/fixtures; protocol fixture checks added to the
security lane.

## Round 2 — fresh-context re-review

A fresh-context reviewer re-checked the range at `b1f176a` and reported one blocking
cluster: oneOf detail truncation dropped exec-script/group branch errors (so seven
fixtures shared a generic message); workspace self-test did not prove all static checks;
and `status.md`/DESIGN still carried retroactive G0a count drift. All were fixed in
`956ee32`: all task oneOf branches included in detail (54/54 invalid fixtures now have
distinct exact error strings), workspace self-test plants preset-escape/binaryDir-build/
binaryDir-source/Cargo/Pixi/JS-write/negative-config/benchmark mutations, and G0a
historical count is restored to 64 (T0B-1 records 82). No open Blocking finding remains
at `956ee32`.

## Freeze record

Contract freeze is recorded in PLAN §14.4 G0b and decision D68: schemas/registry,
diagnostic/CLI/version tables, pre-freeze protocol skeleton (final external protocol
freeze remains G2a1), workspace fixture and benchmark protocol schema are frozen;
subsequent changes follow additive/version rules or a new ruling.
