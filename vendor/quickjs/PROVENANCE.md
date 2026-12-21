# Vendored QuickJS Provenance

| Field | Value |
|---|---|
| Engine | official Bellard QuickJS |
| Snapshot version | `2026-06-04` |
| Upstream tarball | `https://bellard.org/quickjs/quickjs-2026-06-04.tar.xz` (checked live 2026-12-21) |
| Snapshot SHA-256 | `b376e839b322978313d929fd20663b11ba58b75df5a46c126dd19ea2fa70ad2a` |
| License | MIT (Fabrice Bellard, Charlie Gordon); license text in `LICENSE` |
| Patches | none (`patches/README.md`; snapshot files are byte-identical to upstream) |
| Vendored files | engine core only: `quickjs.c/h`, `quickjs-atom.h`, `quickjs-opcode.h`, `cutils.*`, `dtoa.*`, `libregexp.*`, `libunicode*`, `list.h`, `LICENSE`, `VERSION`, `Changelog`, `readme.txt` |

`qjsc`, `qjs`, `quickjs-libc` (`std`/`os` modules), and the test262 tooling are not
vendored or built. The shim and task runner never call `JS_ReadObject`,
`JS_WriteObject`, or bytecode tooling (`qjsc`); bytecode is disabled by construction in
Phase 0a and is verified by `scripts/ci/check-quickjs.py`.

## Update, CVE, fuzz, and ownership policy (T0A-4, LR9; verified 2026-12-21)

- **Owner:** PolyOrch maintainer as the named QuickJS security owner. Lane failure writes
  `target/quickjs-security/escalation.json` (owner, failed target, artifact paths,
  timestamp) and blocks the gate unless an explicit user ruling records triage.
- **Update/CVE procedure:** never auto-follow the latest upstream snapshot. On an
  upstream security fix/CVE, re-vendor the exact snapshot/version and SHA-256 into
  `vendor/quickjs/`, update `SNAPSHOT.sha256`, `VENDOR-MANIFEST.sha256`, this file,
  `scripts/ci/pins.json`, `THIRD_PARTY_NOTICES`, the lockfile `scriptEngine`
  version/snapshot (when the portable lock exists), and a release note; rerun workspace
  tests, regression seeds, ASan/UBSan sanitizer run, and fuzz; run the simulated drill
  `bash scripts/ci/quickjs-cve-drill.sh`. Advisory watch sources: Bellard QuickJS
  `Changelog` / upstream repository, quickjs-ng SECURITY/advisories cross-check, and the
  primary CVE record database (sources in DESIGN §11).
- **Historical CVE floor:** CVE-2025-46687 — missing length check in `JS_ReadString`
  leading to heap buffer overflow (quickjs-ng through 0.9.0; QuickJS before 2025-04-26
  also affected; source: `https://cveawg.mitre.org/api/cve/CVE-2025-46687`, fetched
  2026-12-21). The vendored `2026-06-04` snapshot is after the fixed date, the bytecode
  reader path is never exposed/called, and `tests/negative/quickjs-cve-2025-46687-seed.bin`
  remains a regression corpus seed exercised safely by the parser target.
- **Fuzz targets:** `parser`, `module_loader`, `host_bridge` in
  `crates/polyorch-script/fuzz/quickjs_fuzz.c`; seed corpus in
  `tests/fixtures/quickjs-corpus/<target>/`.
- **Schedule and artifacts:** nightly security lane runs `POLYORCH_FUZZ_SECONDS=300`
  (bounded PR lane default 2 s); corpus/crash/report artifacts are written under
  `target/quickjs-security/`, crash repros are minimized into
  `tests/negative/quickjs-regressions/` during triage, and CI artifacts are retained
  90 days.
- **Sanitizer toolchain pin:** the pinned CI `ubuntu-24.04` runner label's system `cc`
  with fixed flags `-fsanitize=address,undefined -fno-omit-frame-pointer -fwrapv -g -O1`
  (local verification on `gcc 9.4.0 (Ubuntu 20.04.2)`, 2026-12-21; the exact compiler
  version is recorded in `target/quickjs-security/compiler.txt` for each run).
