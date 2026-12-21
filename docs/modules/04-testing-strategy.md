# Testing Strategy

> Part of the [module reference](./00-overview.md). Planned test layers for the
> next-generation implementation (D56-D62); not implemented yet. Every gate/test must be
> observed failing on a planted violation before trusted (C0/C2 negative-proof discipline).

## Layers

| Layer | What it proves | Planned vehicle |
|---|---|---|
| Unit | Config schema/validation, explicit bindings/typed `needs`/cycle detection, canonical JCS digests, graph/plan ordering, copy/link confinement/permissions/atomic replace, environment precedence/secret redaction, exit-code mapping, diagnostic registry coverage/forbidden ad-hoc codes, additive schema compatibility/unknown tolerance, version-range checks, platform prerequisite comparisons | Rust unit tests per crate |
| Operation parity / script runtime | `fs.copy`/`fs.link` single implementation behaves identically via TOML task, leaf CLI (`polyorch fs ...`), and embedded JS host (`polyorch.fs.*`); JS runner isolation, logs/exit/cancellation, time/instruction/memory limits, workspace-confined host fs, absence of arbitrary shell/child-process host API; QuickJS build/pinned version | Rust + fixture tests with real process runner |
| Contract fixtures | Fake in-process adapter (Phase 1) and fake external JSON-RPC provider (Phase 2): initialize/capabilities, plan/run events, explicit cancellation response, reverse-request rejection, batch rejection, malformed/oversize messages, protocol mismatch, timeout, crash/EOF, backpressure | `tests/contract/` |
| Integration fixture | CMake (C/C++) + Cargo (Rust) + embedded JS script + Pixi env: explicit bindings/typed refs/canonical platforms, `graph/plan/doctor` single-JSON, build/test via CMake+Cargo, copy/link/JS script, lock generation, `env install --locked`, `--frozen` pass and planted drift/non-hermetic/missing-tool failures, NDJSON event order/exit codes, dry-run no execution/redaction, provenance/release guard | `tests/fixtures/` |
| Negative/security | Copy/link workspace escape/symlink/out-of-workspace/hardlink cross-device/permission/overwrite, env precedence/pass_env/secrets redaction, no shell/`$` expansion, script limit/cancellation, invalid config/refs/cycles, schema mismatch, dirty dev provenance/release guard; platform prerequisite failures (old glibc, missing GLIBCXX symbol, wrong libc/loader, static/musl rules) when implemented | `tests/negative/` |
| Golden schemas | JSON schemas (config/lock/events/diagnostics), CLI query JSON, NDJSON event envelopes; changes require schema version bump/review | `tests/golden/` |
| Release smoke | Clean Linux x64 download + `.sha256` + cache/offline + wrapper exact-version + frozen rejection + dev override rejection; release only from tagged clean commit; measured glibc/libstdc++ baseline recorded and old-glibc baseline container smoke when declared; dual license files present | release CI |
| Parallel scheduler (Phase 2) | Output overlap/nesting serialization, `exclusive`, fail-fast sibling cancellation/process-tree cleanup, `--keep-going` independent continuation/dependent skip, deterministic event order, `jobs_hint` forwarding, log non-interleaving, signal cancellation | Phase 2 contract/integration suite |
| Managed store (Phase 2) | Pinned catalog digest verification, mirror mismatch rejection, atomic concurrent install lock, offline cache verify, `--frozen` never installs | Phase 2 provider suite |
| Linux compatibility (Phase 2c) | glibc tuple comparison, libstdc++ symbol-version floor, static/musl rules, optional kernel/distro predicates, ELF prerequisite derivation vs explicit raise-not-lower, diagnostics before execution/import | Cross-version container calibration + unit tests |
| Performance baseline | Synthetic 100/1,000/10,000 target graph/plan time and memory measured before any numeric SLO; no cache/daemon/remote before measured triggers (D61/R6) | Benchmark harness skeleton in Phase 0/1 |

## Current Old-Line Tests

The current repository branch still carries the maintenance-only CMake helper surface and
its offline/e2e suites (`tests/run.sh`, `tests/matrix.sh`). They demonstrate the old line
and are not evidence for the next-generation implementation; their environment-conditioned
baseline is recorded in `.agents/memorys/status.md` / `history-archive.md`.

## Related Documents

- [`./03-error-model.md`](./03-error-model.md)
- [`../architecture.md`](../architecture.md)
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §9
- [`../plans/next-gen-orchestrator/PLAN.md`](../plans/next-gen-orchestrator/PLAN.md) §10
