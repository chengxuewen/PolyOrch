# Development Constraints

> Always-on bottom-line layer rendered into every host's resident context.
> Edit this file here, never in a generated host layer.

## Always-On Core (five)

| # | Constraint | Why always-on |
|---|---|---|
| 1 | Verify immediately after every change; on failure STOP, re-read, restore -- never stack a fix on an unverified failure. | The largest measured token-waste source. |
| 2 | Never weaken or bypass a gate to make a change pass. | Gates are the constitution; weakening one hides the failure it catches. |
| 3 | Never hand-edit a generated layer; edit the true source, then re-sync. | Hand edits are silently overwritten and corrupt the projection contract (C7). |
| 4 | No batch starts without the user's explicit authorization; silence or "continue" is not approval. | Stage gates prevent scope creep and cross-stage mixing. |
| 5 | Every conclusion carries evidence (file:line or a reproducible command); unproven claims are labelled speculation. | The evidence standard every review and audit role depends on. |

## PolyOrch-specific constraints

- **Out-of-tree builds:** configure/build suites out of tree (never write `CMakeCache.txt` or
  `CMakeFiles/` into the source tree).
- **Version single source:** on the old CMake line, `project(PolyOrch VERSION ...)` in `CMakeLists.txt`
  and its sentinel/version tests move together; on the next-generation line, the Rust workspace
  version and `.polyorch-version` follow `docs/plans/next-gen-orchestrator/DESIGN.md` §8.
- **Language artifacts:** English for all artifacts (C4); canonical Chinese brand strings and
  marked trigger phrases are the only exceptions (plus `README_zh.md`).
- **Generated layer:** `.agents/` is the source; generated hubs and MCP/openCode layers are checked
  by `python3 scripts/agents/agents-cli.py check` (C7).
- **Next-generation architecture (D56-D65) is binding on new work:** static `polyorch.toml` with
  explicit typed `needs` only (no auto cross-target manifest inference, no `[workspace] members`
  / singular `[target.*]` / untyped deps / target outputs / TOML conditions in v1); explicit
  `[env.*]` bindings and host-first tools (Phase 2 narrow managed store `pixi`/optional `uv` only;
  no implicit adapter discovery/mode/external-manager delegation/toolchain Bundle); single embedded
  QuickJS JS script stack with single Rust operation registry for `copy`/`link` (no external
  Python/Node/Lua orchestration runtime, no duplicate script libraries, no arbitrary JS shell/
  child-process host binding); packaging/compiler link remain native-tool/graph-task work; no v1
  task cache/CAS/Bundle/CacheBackend/BundleStore/TUI/Web/IDE; Linux x64 + Pixi v1 with structured
  platform prerequisites on the D62/S4 compatibility model; diagnostic codes/schema versions follow
  D61/R5. Changes require explicit new rulings and updated docs/tests.

## Lockfiles and reproducibility

- Commit lockfiles beside any manifest whose resolution they pin (for example
  `pkg-deps/conan-tool/pixi.lock`); never hand-edit a lockfile.
- `.agents/pixi.toml` is governance tooling only; do not treat it as a product manifest.

## Scope boundary

PolyOrch's target product is the next-generation Rust CLI/TOML orchestrator (D56-D65): implementation
lives in a Rust workspace under `crates/` (plus `schemas/`, `tests/`, `tools/` per DESIGN §1) on the
replacement branch `next`. The current branch still carries the old CMake helper surface under
`cmake/`, `tests/`, `examples/`, which is maintenance-only (D61/R1) until the v0.1.0 cutover. Governance
lives under `.agents/` and `scripts/agents/`; old-line details are historical and not a compatibility
contract for new crates.
- **D64 implementation invariants:** lock is portable per-platform resolution (host
  observations local-state/provenance; no output digests/CLI-adapter package versions in
  identity); `plan`/`--dry-run` readonly probes only, configure explicit, `--frozen`
  PolyOrch no network/download/install/lock-env writes with outputs/logs/provenance
  allowed and no host hermetic claim; single-provider bindings/`platform_sets`/closed
  config/no free-form metadata; fd-relative fs confinement + fd-safe copy/link + allowlist
  archive extraction + private cache/run dirs + workspace write lock; pinned official
  QuickJS 2026-06-04 (no std/os/bytecode, deterministic profile, limits, `.d.ts`,
  update/fuzz/notices); core-computed canonical tree SHA-256 provenance/artifacts and
  best-effort streaming literal secret redaction; exact git porcelain-v2 release guard;
  plugins only via `[plugins.<id>]` explicit command/clean env/secrets + lock/local digest
  verification + four-face JSON-RPC fixtures; phase gates 0a/0b/1a/1b/2a-1/2a-2/2b/2c/3.
- **D65 contributor bootstrap boundary:** new-line repo-root `bootstrap.sh` is the sole
  contributor entry for v1 Linux x64 (`-h`/`--help` side-effect-free exit 0; unknown arg
  exit 2; failure exit 1); A+ compiler probe uses `CC`/`cc`/`gcc`/`clang` with compile+link
  check, reuses existing virtual env, interactive prompt default Y installs distro package,
  non-interactive only with `--install-compiler`, `--no-install-compiler` forbids writes;
  no system upgrade/rc/PATH/global Cargo-config writes/compiler overwrite/`curl|sh`
  compiler; `--mirror cn` invocation-scoped only, never writes user/repo Cargo/shell
  config; commit `rust-toolchain.toml`/`Cargo.lock`/MSRV + pinned rustup-init SHA-256;
  no default Zig/Pixi/Nix; released-binary users need no Rust/C compiler; old governance
  `bootstrap.sh` not carried; repo bootstrap is separate from `polyorch init`/`doctor`,
  D62/S5, and runtime `--frozen`.
