# Minimal Vertical Workspace Fixture (T0B-4)

Target v1 demo workspace for Phase 1a/T1A-11: CMake (native preset), Cargo
(`crates/host`), Pixi typed env binding (`pixi.toml`/`pixi.lock`), and embedded JS task
`tools/gen_bindings.js`. Static contracts validate at Phase 0b (`scripts/ci/validate-workspace-fixtures.py`);
real CMake/Cargo/Pixi/QuickJS end-to-end execution is activated in T1A-6/T1A-7/T1A-11.

Probe-purity expectations to be asserted in T1A-3/T1A-11: `plan`/`--dry-run` perform only
read-only probes (static manifest/preset/lock reads; no configure, no task execution, no
writes); CMake File API configure is explicit; `--frozen` never downloads/materializes
or rewrites `polyorch.lock`/Pixi files; declared outputs only under `out/`, `generated/`,
`.polyorch/build/`.
