# G0a Gate Evidence (2026-12-21)

Candidate code commit: `8720b1d` (docs/evidence commit follows).
Schema/registry aggregate: `sha256:86b09d453c3f932cb11b1b90e3401752aae2cf457743441a7e3dc20093abcf30` (6 schema files + diagnostics.json).

## Commands and results

- `bash scripts/check.sh --strict` -> ok=34 skip=0 optional_skip=0 fail=0 (new legs:
  conventions, ci-workflows, quarantine, gate-evidence, tests-layout, licenses,
  schema-drafts, doc-examples, quickjs, agentskit-boundary).
- `bash scripts/ci/run-lane.sh fast|msrv|integration|security|system|perf` -> all PASS
  locally (security: check-quickjs, sanitizer/fuzz 2 s PR default, escalation self-test,
  CVE drill, compiler-allowlist and planted-UB checks; system: bootstrap matrix + pinned
  image clean-rootfs smoke ~3 min).
- `bash scripts/ci/test-bootstrap.sh` -> 75 checks, 0 failures.
- `bash scripts/ci/clean-container-smoke.sh` -> PASS (pinned debian:bullseye-slim digest
  e5b6442d..., pinned Debian snapshot 20260824T000000Z compiler; fresh HOME downloaded
  rustup-init 1.29.4 + toolchain 1.100.1 and built target/debug/polyorch).
- `python3 scripts/ci/validate-schemas.py` -> ok (6 schema files, 64 fixtures, 7 JSON).
- `python3 scripts/ci/check-doc-examples.py` -> ok (doc TOML examples validate;
  contradictions clean incl next-gen DESIGN/ARCHITECTURE).
- `python3 scripts/ci/check-quickjs.py` -> ok; `bash scripts/ci/test-quickjs.sh` and
  `bash scripts/ci/quickjs-cve-drill.sh` -> PASS.
- `python3 scripts/ci/check-agentskit-boundary.py` -> ok (release gate remains block as
  documented); `agents-cli.py check`/`--staged`, `test_agents.py`, `gate-mcp`/MCP probes
  pass.

## Negative proofs (red on planted violation)

- check-conventions: C1/C2/C5/C6 planted -> red; check-entry broken contract -> red;
  check-tree-hygiene stray/spaced/unlisted -> red; check-inventory drift -> red.
- validate-schemas invalid fixture/propertyNames/placeholder/malformed/fixture gaps -> red;
  check-doc-examples invalid env binding/contradiction -> red.
- check-ci-workflows unpinned action/write permission/floating runner/missing runner
  pin/required job/image digest -> red; check-quarantine missing/expired/evidence-use/
  unparseable ledger -> red; check-gate-evidence incomplete/unchecked/weak proof/artifact
  reference -> red; run-lane empty/blank/missing/failing command -> red; run-msrv
  missing toolchain/version mismatch -> red.
- test-bootstrap broken compile/link/exec probe, SHA-256 mismatch, mirror persistence,
  cross-project leakage of compiler CC, curl|sh/compiler downloader -> red; test-quickjs
  empty seed/corpus, injected failure escalation, compiler allowlist mismatch, planted
  UB -> red.
- check-agentskit-boundary license/pin/HEAD mismatch/pack copy/archive-pack/release
  bypass -> red.
