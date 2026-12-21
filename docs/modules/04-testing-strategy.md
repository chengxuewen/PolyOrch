# Testing Strategy

> Part of the [module reference](./00-overview.md). Test layers for the next-generation
> implementation (D56-D65); Phase 0a lane/validator scaffolds and draft schema fixtures are
> in place on `next`, with phase test subjects activated by their owning tasks. Every
> gate/test must be observed failing on a planted violation before trusted (C0/C2).

## Layers

| Layer | What it proves | Planned vehicle |
|---|---|---|
| Phase 0b freeze gate | Schema lint/golden; config strict unknown keys; unknown-field/event/enum tolerance; example workspace validates; diagnostic registry coverage/forbidden ad-hoc codes; four-face fake fixture skeletons; benchmark protocol skeleton | Schema/golden tests + fixture skeleton |
| Unit / contracts | Config/task/binding/platform_set/plugin schema; typed selectors/native names; canonical artifact ref grammar/needs verbs/cycles/duplicates/ambiguous bare ids; lock JCS/per-platform portability/patch no-churn/QuickJS mismatch/system rejection; copy/link fd-relative confinement/TOCTOU race/special/multi-link/symlink/glob/atomic-dir failure; archive adversarial extraction; JS host API/module confinement/limits/determinism/redaction; core-recomputed digests; release guard matrix; exit/status matrix; CLI selector/operand/flags; diagnostic registry/help | Rust unit tests + golden fixtures |
| Adapter/provider contracts | CMake out-of-tree/source-tree binaryDir rejection/File API lifecycle/native selectors/artifact locators; Cargo package/profile/features/offline flags/JSON messages; process task-schema manifest; Pixi typed binding/read-only probe/mode command traces (frozen never materializes; never Pixi --frozen as freshness substitute); provider contribution/conflict/artifact handoff/container host-side ops; capability cards | Fake in-process fixtures + real fixture |
| Operation/script runtime | `fs.copy`/`fs.link` parity TOML/leaf CLI/JS host + host fs primitives; hidden/write-only-declared outputs; symlink/hardlink/permission/cross-device diagnostics; QuickJS pinned snapshot/license/fuzz/ASan/UBSan; runner limits/time/memory/stack/ticks/log buffer/override; cancellation/process-tree cleanup; deterministic TZ/clock/PRNG; no std/os/bytecode/shell/network | Rust/fixture tests + sanitizer/fuzz CI |
| CLI/machine/events | Query single JSON always incl. failure; execution NDJSON always ending runFinished incl. pre-run failure; event payload/status enums/golden; timestamps ignored in deterministic tests; single-task order vs parallel partial-order invariants; diagnostics object/registry/help; exit matrix incl partial SKIP/platform boundaries/cancel/timeout and v1 rejection of Phase 2 flags/keep-going; schema export complete; leaf fs args/JSON/exit | Golden snapshots + command tests |
| Provenance/artifacts/secrets/release guard | Canonical tree SHA-256 golden (sorting/exec/symlink/ignore timestamps-owner-order/special reject); core recomputes spoofed adapter/plugin metadata; provenance/artifact schema version tolerance; private run dir 0700/log 0600/atomic writes; secrets precedence/missing pass_env/missing secret/streaming chunk redaction + documented non-guarantees; release guard matrix (staged/unstaged/untracked/ignored/submodule/dev override/no git/declared output exclusion/start vs end) | Unit/integration/negative tests |
| Scheduler/lifecycle/workspace | v1 sequential ordering; timeout/cancel TERM→KILL/process group+subreaper/double-fork orphan sweep/optional cgroup; workspace single-writer lock fail exit 2/leaf fs lock/read-only queries concurrent; run dirs/log retention; stalled stdout backpressure only coalesces taskLog, lifecycle never dropped/bounded memory; Phase 2 fake jobserver token pool/bounded adapter else exclusive/exclusive tasks/output-resource conflicts/fail-fast/keep-going | Fixture/integration tests |
| Plugin/external protocol (Phase 2a-1) | `[plugins]` config/clean env/secrets/no implicit PATH/no download/lock+local digest mismatch/release guard tracking; four-face fake external plugins positive/negative: initialize/version/capabilities, readonly vs configure, resolve/lockIdentity/materializeLocked/verifyLocked, run+$/event correlation/redaction, cancel response/race/late/after-cancel, batch/reverse/pre-init/unknown/malformed/utf8/newline/oversize/timeout/crash/EOF/shutdown exit codes/error mapping/pluginCode/artifact spoof recompute | Four fake external plugin fixtures + negative suite |
| Cross-document / docs | Single normative source per contract; links resolve; examples validate v1; contradictions/stale authority/historical naming corrected; CONTRIBUTING/SECURITY/DCO/license/credential backup docs present; C1-C10 governance gates | Doc lint + `bash scripts/check.sh --strict` |
| Contributor bootstrap (D65) | `bootstrap.sh -h`/`--help` side-effect-free exit 0 no network/tool checks; unknown arg exit 2; compile+link probe rejects missing/broken compiler; existing `CC`/virtual-env skips install; interactive default-Y package install/re-probe; non-interactive default no system mutation/exit 1; `--install-compiler` unattended; `--no-install-compiler` blocks writes; no upgrade/rc/global Cargo config/overwrite; pinned rustup-init SHA-256 verify; `rust-toolchain.toml` install + `cargo build --locked`; `--mirror cn` invocation-scoped only; clean-container package matrix; rerun idempotent; `--release`; old governance bootstrap absent | Clean container CI matrix + fake tool/package-manager and failure-path tests |
| Release smoke | Clean Linux x64 download + `.sha256` + wrapper pre-CLI mode parity + private cache/secure extraction/offline/reverify/dev-override rejection; release only from clean tagged commit; measured glibc/libstdc++ baseline recorded; unconditional old-glibc pinned-image smoke; MIT OR Apache-2.0 + THIRD_PARTY_NOTICES (QuickJS MIT) present; integrity-only wording | release CI |
| OS/parallel (Phase 2) | Output overlap/nesting/glob/symlink aliases/resource key serialization, `exclusive`, fail-fast sibling cancellation & process-tree cleanup, keep-going independent/skip dependents, jobs_hint/jobserver bounded tests, log non-interleaving, signal cancellation, bounded adapter/exclusive fallback | Phase 2 contract/integration suite |
| Managed store (Phase 2a-2) | Pinned catalog digest verification, mirror mismatch rejection, archive allowlist/adversarial extraction, atomic concurrent install lock, stale-lock recovery, private cache perms, offline reverify, `--frozen` never installs | Phase 2 provider suite |
| Linux compatibility (Phase 2c) | glibc tuple comparison, GLIBCXX/CXXABI symbol-family floors, static/musl rules, optional kernel/distro predicates, ELF class/machine derivation vs explicit raise-not-lower, diagnostics before execution/import | Cross-version containers + unit tests |
| Performance/measurement | Benchmark protocol 100/1k/10k synthetic targets (hardware/OS/runner, cold/warm, >=5 repeats, median/min/max/memory peak, baseline artifact); Phase 3 opt-in exported metrics formula validation; no silent telemetry | Benchmark harness + baseline artifacts |

## Old-Line Tests

The old CMake helper surface lives on the old line with its offline/e2e suites
(`tests/run.sh`, `tests/matrix.sh`); they are not evidence for the next-generation
implementation. Branch `next` uses `scripts/ci/run-lane.sh` lanes and the new
`tests/{contract,fixtures,negative,golden}` layout; old-line history and baseline are
recorded in `.agents/memorys/history-archive.md`.

## Related Documents

- [`./03-error-model.md`](./03-error-model.md)
- [`../architecture.md`](../architecture.md)
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §9
- [`../plans/next-gen-orchestrator/PLAN.md`](../plans/next-gen-orchestrator/PLAN.md) §10
