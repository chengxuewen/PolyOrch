# Contributing to PolyOrch

PolyOrch is developed on the `next` branch as a Rust workspace CLI driven by closed
static `polyorch.toml`. The old CMake line is maintenance-only until the v0.1.0 cutover
(see [docs/derived/migration.md](docs/derived/migration.md)).

## Development setup

```bash
./bootstrap.sh                 # probe/install compiler with consent, pinned Rust, cargo build --locked
./bootstrap.sh --mirror cn      # invocation-scoped China mirror; writes no persistent config
./bootstrap.sh --release        # release profile
./bootstrap.sh --help           # side-effect-free help
```

The contributor bootstrap honors `CC`, installs only the pinned `rustup-init`
(version + SHA-256 in `scripts/ci/pins.json`), and never writes shell rc or Cargo config
files. Released-binary users do not need Rust or a C compiler.

Agent governance tooling lives in the `tools/AgentsKit` git submodule. `bootstrap.sh`
does not fetch it (its contract stays unchanged); initialize it once with either:
```bash
./polyorch.sh agents sync      # write command auto-initializes the submodule
git submodule update --init --recursive
```
Read-only commands (`agents check|status`, pre-commit hooks) fail closed offline when
the submodule is missing and print this hint; `agents sync --fetch` forces the pinned
submodule update.

## Verification before opening a change

Run the same gates CI uses:

```bash
bash scripts/check.sh --strict
bash scripts/ci/run-lane.sh fast
bash scripts/ci/run-lane.sh integration
bash scripts/ci/run-lane.sh system
cargo test --workspace --locked
```

Each gate/check must have a negative proof (planted violation observed red); do not
weaken a gate to make a change pass. New non-trivial behavior needs a test or
assert-based self-check. All repository artifacts are English (C4); chat may use the
user's language.

## Commit sign-off (DCO, no CLA)

New commits after the cutoff recorded in
[`docs/governance/dco.json`](docs/governance/dco.json) require a Developer Certificate of
Origin sign-off trailer matching the author or committer email:

```bash
git commit -s -m "feat(scope): lowercase imperative summary"
```

Historical commits are exempt and are not rewritten. CI runs
`python3 scripts/ci/check-dco.py --range <range>` on new commits; no CLA is adopted
(LR5). By signing off you certify the DCO 1.1 terms for your contribution; see
[`docs/governance/license-transition.md`](docs/governance/license-transition.md).

## Scope boundaries

- No external orchestration interpreter, no duplicate `copy`/`link` implementations,
  no inferred cross-target edges, no TOML condition/interpolation language, no v1 task
  cache/CAS/Bundle/Web/IDE plugin, no host hermetic claim. The TUI stays a thin frontend
  over the CLI engine (D78 line/streaming + D80 full-screen UI + D81 Workspace
  Outline/mouse/scrollbar/Action Palette with `--plain` fallback; no duplicate
  scheduler or credential ownership).
- Keep `polyorch.toml` closed and static; native tools/manifests stay authoritative.
- Report security issues per [SECURITY.md](SECURITY.md), never in public issue details
  containing secret values.

## Governance references

- `.agents/memorys/conventions.md` — runnable governance checks C0-C10
- `CONSTRAINTS.md` — generated constraint hub
- `docs/modules/00-overview.md` — target module contracts
- `docs/derived/onboarding.md` — fresh CI, Dev Container, package-manager matrix
