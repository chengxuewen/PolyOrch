# T0A-5 Contract Closure Review Record

Date: 2026-12-21
Scope: DESIGN §12 (Phase 0a contract closure), seven draft files under `schemas/`,
fixtures under `tests/fixtures/schema/`, `scripts/ci/validate-schemas.py`.

## Fresh-context review (round 1)

An independent fresh-context review checked task T0A-5 completeness and found:

- **Blocking:** missing review/LR4 record; §12.1a evidence cells listed intended rather
  than recorded results; per-kind task constraints not enforced in the draft schema;
  artifact-ref patterns accepted `..` segments.
- **Optional/Nit:** `platformPrereqs` dead `$defs` and §3 `libstdcxx_family` wording;
  benchmark `scenario` grammar conflict; JSON-RPC `-32001..-32007` range wording;
  `--keep-going` Phase 2 consistency; lock `host-path` fixture not exercising a real
  path; identifier-map key constraints/validator `propertyNames`; recursive placeholder
  lint and fail-closed fixture requirement; provenance determinism/gate-result fields
  and `protocolVersion` pattern; `.polyorch.local.toml` shape; registry `help` text;
  fixture-count arithmetic.
- **Resolutions:** all findings were fixed in the same working range: the task schema was
  split into per-kind `oneOf` variants (copy/link `outputs` rejection, link string-only
  `from`, exec command XOR script, group needs-only); artifact/need/lock/events/
  provenance patterns add a `..` negative lookahead; `propertyNames` and recursive lint
  are implemented in `validate-schemas.py` with fail-closed fixtures; new negative
  fixtures cover these cases (64 total); provenance/registry/design docs were aligned;
  §12.6 uses `targets-100|targets-1000|targets-10000`; range and keep-going wording was
  corrected; `.polyorch.local.toml` is documented as a closed `source`-only override.

## Revalidation after fixes

- `python3 scripts/ci/validate-schemas.py --self-test` — pass.
- `python3 scripts/ci/validate-schemas.py` — ok (6 schema files, 64 fixtures, 7 JSON
  files including `diagnostics.json` registry with 98 codes and help text).
- `python3 scripts/ci/check-doc-examples.py` — ok (tutorial/CLI/DESIGN/ARCHITECTURE
  TOML examples validate; contradictions clean).

## LR4 delegation and escalation record

- LR4 delegates technical contract defaults to T0A-5: field/key spellings, numeric
  tables, diagnostics registry, CLI/selector grammar, lock/local-state shapes,
  platform-prerequisite grammar/ELF scanner choice, limits defaults, release-guard
  flags, protocol tables, benchmark protocol. Those defaults are recorded in DESIGN §12
  with draft schema/fixture/validator evidence; no architecture, external, license, or
  cost decision was made in T0A-5.
- External facts verified live (2026-12-21) and cited in DESIGN §11: GitHub Artifact
  Attestations/Sigstore, GitHub Immutable Releases, Docker Build attestations.
- User ruling 2026-12-21 (recorded in `docs/governance/agentskit-status.json`): do not
  push AgentsKit local commits `a27213d`/`8002e14` (local carry policy approved; commit
  locally only); internal-use license confirmed sufficient, while public
  distribution/archiving/exposure and pack/template copies remain blocked pending a
  separate public license confirmation (`check-agentskit-boundary.py --release-gate`).
