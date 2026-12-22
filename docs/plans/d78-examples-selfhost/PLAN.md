# D78 Examples and Self-Hosting Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use parallel-subagent-delivery (recommended, for multi-task dispatch) or executing-plans (inline) to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a tracked repo-root dogfood configuration and a public multi-language example workspace for the five core stacks (C/C++ CMake, Rust Cargo, C# dotnet, Python uv, JS/TS pnpm), with deterministic tests and tutorial documentation.

**Architecture:** The root `polyorch.toml` uses the existing Cargo adapter against this workspace with an explicit non-hermetic system environment. The public example lives under `examples/tutorial/` with real native manifests/sources and a single `polyorch.toml`; existing language adapters are reused unchanged. Automated tests validate schema/query/plan behavior and command mapping through fake-tool boundaries where host toolchains are absent.

**Tech Stack:** Rust workspace CLI, closed TOML schema v1, CMake, Cargo, dotnet, uv, pnpm, Rust integration tests, Python gate validators.

**Spec:** `docs/plans/next-gen-orchestrator/PLAN.md` §2.7 (D78) and existing contracts in `docs/derived/cli.md`, `docs/derived/adapters.md`, `docs/derived/environment.md`, and `docs/tutorials.md`.

## Global Constraints

- Work on branch `next`; do not push or publish; every new commit uses `git commit -s` and C9 shape (`type(scope): lowercase imperative`, <=72 chars, body lines <=72).
- Use existing adapters/providers and closed schema v1; no new adapter logic, new config language features, cache/CAS/Bundle, or old CMake compatibility.
- Public examples cover only the first-phase core five stacks; Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild, and Colcon/ROS 2 public examples/tutorials stay deferred and existing adapters/fixtures remain unchanged.
- `examples/` must be added to the tracked-tree allowlist in `scripts/check-tree-hygiene.py` and named in `AGENTS.md` STRUCTURE; never hand-edit generated regions.
- Root dogfood configuration uses `provider = "system"` (explicit non-hermetic host env); never claim locked/frozen reproducibility for it.
- Real uv/pnpm/dotnet toolchains may be absent; deterministic tests use the existing fake-tool boundary and documentation must state real prerequisites without claiming local real-tool verification.
- All repository artifacts are English (C4); Chinese only in chat.
- Run affected checks immediately; verify with `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, `bash scripts/check.sh --strict`, and affected CI lanes.

## Review Focus

1. Adding root `polyorch.toml` must not make existing tests discover the repo-root manifest accidentally or leave workspace state behind; tests use temp workspaces or explicit `--manifest` paths.
2. Example configuration paths/locks must be schema-valid and reject stale/missing native manifests; validator drift must fail red.
3. Multi-language example tests must not claim real toolchain execution where tools are absent; fake-tool command mapping and documented prerequisites must stay honest.
4. Root dogfood `provider = "system"` must not be described as locked/frozen capable or hermetic.
5. Adding `examples/` must keep tree-hygiene, inventory, docs links, and generated-layer checks green; untracked old `examples/python-basic` residue must not be committed.

---

### Task 1: Enable the tracked `examples/` tree and documentation hub

**Files:**
- Modify: `scripts/check-tree-hygiene.py`
- Create: `examples/README.md`
- Modify: `AGENTS.md` (hand-maintained STRUCTURE tree only)
- Modify: `docs/README.md` (Doc Map table)

**Interfaces:**
- Consumes: existing tree-hygiene self-test and docs-link checks.
- Produces: tracked top-level `examples/` path allowed by `scripts/check-tree-hygiene.py`; `examples/README.md` as public example index.

- [x] **Step 1: Add the failing allowlist expectation**

Add `"examples/README.md"` to the clean path list in `scripts/check-tree-hygiene.py::self_test()`.

Run: `python3 scripts/check-tree-hygiene.py --self-test`
Expected: FAIL with `root entry not allowlisted: examples/README.md`.

- [x] **Step 2: Allow the tree and add the hub**

Add `"examples"` to `ROOT_ALLOWED` in `scripts/check-tree-hygiene.py`. Create `examples/README.md` with:
- purpose of the public example workspace;
- table of core five stacks and example path;
- note that Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild, and Colcon/ROS 2 public examples are deferred;
- link/commands in backticks to `polyorch --manifest examples/tutorial/polyorch.toml ...` (do not add a Markdown link before the target exists).

Add an `examples/` entry to the STRUCTURE tree in `AGENTS.md` and an `Examples` row plus reading-path mention in `docs/README.md` using relative existing links only (`./tutorials.md` etc.).

- [x] **Step 3: Sync/check governance and docs**

Run:
```bash
python3 scripts/check-tree-hygiene.py --self-test && python3 scripts/check-tree-hygiene.py
python3 scripts/agents/agents-cli.py sync && python3 scripts/agents/agents-cli.py check
python3 scripts/agents/check-inventory.py --self-test && python3 scripts/agents/check-inventory.py
python3 scripts/check-docs-links.py --self-test && python3 scripts/check-docs-links.py
```
Expected: all PASS.

- [x] **Step 4: Commit**

```bash
git add scripts/check-tree-hygiene.py examples/README.md AGENTS.md docs/README.md docs/governance/CONTEXT-BUDGET.md
git commit -s -m "docs(examples): add tracked examples tree and hub"
```

---

### Task 2: Add the repo-root dogfood configuration and contract test

**Files:**
- Create: `polyorch.toml`
- Create: `crates/polyorch-cli/tests/d78_selfhost.rs`
- Modify: `scripts/ci/validate-workspace-fixtures.py`

**Interfaces:**
- Consumes: existing Cargo adapter/target selectors and `plan`/`list` query contracts.
- Produces: root target selector `target:self` with a Cargo build step (`target:self#build`); validator check for the root config.

- [x] **Step 1: Write the failing self-host contract test**

Create `crates/polyorch-cli/tests/d78_selfhost.rs` following the binary-invocation helper style of `crates/polyorch-cli/tests/vertical.rs`:
- compute repo root from `env!("CARGO_MANIFEST_DIR")/../..`;
- run `polyorch --manifest <repo>/polyorch.toml list --json` in the repo root; assert exit 0, JSON envelope `command == "list"`, and target `self` present;
- run `polyorch --manifest <repo>/polyorch.toml plan target:self --json`; assert exit 0, `data.selector == "target:self"`, and `data.steps` contains `target:self#build`;
- run `polyorch --manifest <repo>/polyorch.toml list --json` and assert the target list is sorted/stable and contains only `self`.

Run: `cargo test --locked -p polyorch-cli --test d78_selfhost`
Expected: FAIL because root `polyorch.toml` is missing.

- [x] **Step 2: Add the root configuration**

Create root `polyorch.toml` with exact schema-v1 content:

```toml
[workspace]
name = "polyorch"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "host"
exec = "host"
platform_set = "linux"

[platform_sets.linux]
platforms = ["linux-x64"]

[env.host]
provider = "system"

[exec.host]
provider = "host"

[targets.self]
adapter = "cargo"
manifest = "Cargo.toml"
profile = "dev"
```

- [x] **Step 3: Extend the workspace fixture validator**

In `scripts/ci/validate-workspace-fixtures.py::scan(root)`:
- require `root / "polyorch.toml"`, parse with `doc.parse_toml`, validate against `schemas/polyorch.schema.json`;
- assert `targets.self.adapter == "cargo"`, `targets.self.manifest == "Cargo.toml"`, `env.host.provider == "system"`, and the manifest file exists.

In `self_test()` copy `polyorch.toml` into the temp root and add one planted mutation (for example change `targets.self.manifest` to `missing.toml`) that must fail the validator before restoring it.

- [x] **Step 4: Run targeted verification and commit**

Run:
```bash
cargo test --locked -p polyorch-cli --test d78_selfhost
python3 scripts/ci/validate-workspace-fixtures.py --self-test
python3 scripts/ci/validate-workspace-fixtures.py
```
Expected: test PASS and validator PASS with planted mutation red.

```bash
git add polyorch.toml crates/polyorch-cli/tests/d78_selfhost.rs scripts/ci/validate-workspace-fixtures.py
git commit -s -m "feat(examples): add root dogfood config"
```

---

### Task 3: Add the public five-stack example workspace and tests

**Files:**
- Create: `examples/tutorial/README.md`
- Create: `examples/tutorial/polyorch.toml`
- Create: `examples/tutorial/cpp/CMakeLists.txt`
- Create: `examples/tutorial/cpp/CMakePresets.json`
- Create: `examples/tutorial/cpp/lib.c`
- Create: `examples/tutorial/cpp/main.cpp`
- Create: `examples/tutorial/rust/Cargo.toml`
- Create: `examples/tutorial/rust/Cargo.lock`
- Create: `examples/tutorial/rust/src/main.rs`
- Create: `examples/tutorial/dotnet/TutorialApp.csproj`
- Create: `examples/tutorial/dotnet/Program.cs`
- Create: `examples/tutorial/dotnet/packages.lock.json`
- Create: `examples/tutorial/python/pyproject.toml`
- Create: `examples/tutorial/python/uv.lock`
- Create: `examples/tutorial/python/src/polyglot_example/__init__.py`
- Create: `examples/tutorial/python/tests/test_example.py`
- Create: `examples/tutorial/js-ts/package.json`
- Create: `examples/tutorial/js-ts/pnpm-workspace.yaml`
- Create: `examples/tutorial/js-ts/pnpm-lock.yaml`
- Create: `examples/tutorial/js-ts/src/index.js`
- Create: `examples/tutorial/js-ts/test/index.test.js`
- Create: `examples/tutorial/js-ts/packages/ts-core/package.json`
- Create: `examples/tutorial/js-ts/packages/ts-core/tsconfig.json`
- Create: `examples/tutorial/js-ts/packages/ts-core/src/index.ts`
- Create: `examples/tutorial/js-ts/packages/ts-core/test/index.test.mjs`
- Create: `crates/polyorch-cli/tests/d78_examples.rs`
- Modify: `scripts/ci/validate-workspace-fixtures.py`

**Interfaces:**
- Consumes: built-in `cmake`, `cargo`, `dotnet`, `python`, and `node` adapters; `system`/`host` bindings.
- Produces: example target ids `cpp`, `rust`, `dotnet`, `python`, `node_js`, `node_ts`; deterministic example contract tests.

- [x] **Step 1: Write the failing example contract test**

Create `crates/polyorch-cli/tests/d78_examples.rs`:
- helper copies `examples/tutorial` into a unique temp directory;
- run `polyorch list --json`, assert target ids include `cpp`, `rust`, `dotnet`, `python`, `node_js`, `node_ts`;
- run `describe target:<id> --json` for each target and assert adapters `cmake`, `cargo`, `dotnet`, `python`, `node`, `node`;
- run `plan target:<id> --json` for each target and assert exit 0 plus expected step reference (for example `target:cpp#build`, `target:rust#build`, `target:dotnet#build`, `target:python#build`, `target:node_js#build`, `target:node_ts#build`);
- assert no `polyorch.lock` or `.polyorch` directory exists after the read-only queries;
- add a fake-tool execution test path: create executable fake `uv`, `pnpm`, and `dotnet` scripts in temp `fakebin` (modeled on the fake-tool branches in `crates/polyorch-cli/tests/t2b_adapters.rs`), prepend `fakebin` to `PATH`, and assert `build`/`test` commands for `python`, `node_js`, and `node_ts` exit 0 while trace files contain expected native commands. Do not fake C++/Rust execution here; their real adapter builds are covered by `crates/polyorch-adapters/tests/{cmake_adapter,cargo_adapter}.rs` and `vertical.rs`.

Run: `cargo test --locked -p polyorch-cli --test d78_examples`
Expected: FAIL because `examples/tutorial` is missing.

- [x] **Step 2: Add the example workspace**

Create `examples/tutorial/polyorch.toml`:

```toml
[workspace]
name = "tutorial"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"
platform_set = "linux"

[platform_sets.linux]
platforms = ["linux-x64"]

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[targets.cpp]
adapter = "cmake"
manifest = "cpp/CMakePresets.json"
preset = "release"
native_target = "polyglot_cpp"

[targets.rust]
adapter = "cargo"
manifest = "rust/Cargo.toml"
package = "polyglot_rust"
profile = "dev"

[targets.dotnet]
adapter = "dotnet"
manifest = "dotnet/TutorialApp.csproj"
profile = "Release"

[targets.python]
adapter = "python"
manifest = "python/pyproject.toml"
package = "polyglot-python-example"

[targets.node_js]
adapter = "node"
manifest = "js-ts/package.json"
package = "polyglot-node-js"

[targets.node_ts]
adapter = "node"
manifest = "js-ts/package.json"
package = "@polyglot/ts-core"
```

Add native projects:
- `cpp/CMakeLists.txt` enables `C` and `CXX`, builds a static C library from `lib.c` and executable `polyglot_cpp` from `main.cpp`, links them, and registers a smoke test; `CMakePresets.json` uses version 3 and `binaryDir` under `${sourceDir}/../.polyorch/build/cpp/release` (outside `cpp/`, inside the example workspace);
- `rust/` is a small binary crate `polyglot_rust` with committed `Cargo.lock`;
- `dotnet/` has a net8.0 console project `TutorialApp.csproj`, `Program.cs`, and `packages.lock.json` with `version: 1` and `net8.0` dependency entry;
- `python/` mirrors `tests/fixtures/languages/python` (`pyproject.toml`, `uv.lock` with package `polyglot-python-example`, source package under `src/polyglot_example`, pytest test file);
- `js-ts/` is a pnpm workspace with root package `polyglot-node-js` (`workspaces: ["packages/*"]`) containing JS source/test, and member package `@polyglot/ts-core` with `tsconfig.json`, TS source, and test; `pnpm-lock.yaml` is lockfileVersion 9 with importers `.` and `packages/ts-core`. Keep scripts/dependencies free of network-required packages (use the same local/echo-style build/test mapping as the existing Node fixture unless a real dependency is already locked in-repo).

Create `examples/tutorial/README.md` with:
- prerequisites per stack (CMake/Ninja, Cargo, dotnet SDK, uv, Node/pnpm);
- read-only commands `polyorch --manifest examples/tutorial/polyorch.toml list --json` and `plan target:<id> --json`;
- normal-mode `build`/`test` examples per target and a note that `env.dev` uses explicit non-hermetic `system` provider;
- statement that Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild, and Colcon/ROS 2 public examples are later scope.

- [x] **Step 3: Extend the workspace fixture validator for the public example**

In `scripts/ci/validate-workspace-fixtures.py::scan(root)`:
- parse `examples/tutorial/polyorch.toml` with `doc.parse_toml`, validate against the config schema;
- verify required native files exist (`cpp/CMakeLists.txt`, `cpp/CMakePresets.json`, `rust/Cargo.toml`, `rust/Cargo.lock`, `dotnet/TutorialApp.csproj`, `dotnet/packages.lock.json`, `python/pyproject.toml`, `python/uv.lock`, `js-ts/package.json`, `js-ts/pnpm-workspace.yaml`, `js-ts/pnpm-lock.yaml`, `js-ts/packages/ts-core/package.json`);
- cross-check Cargo package name, dotnet lock structure, Python uv lock package name, and Node pnpm lock importers/package names against the selectors;
- add `examples` to the self-test copy set and add one planted mutation (for example remove the Python lock package name or change a target manifest path) that must fail before restoring.

- [x] **Step 4: Run targeted verification and commit**

Run:
```bash
cargo test --locked -p polyorch-cli --test d78_examples
python3 scripts/ci/validate-workspace-fixtures.py --self-test
python3 scripts/ci/validate-workspace-fixtures.py
```
Expected: PASS; planted validator mutation red.

```bash
git add examples/tutorial crates/polyorch-cli/tests/d78_examples.rs scripts/ci/validate-workspace-fixtures.py
git commit -s -m "feat(examples): add five-stack polyglot workspace"
```

---

### Task 4: Document examples/self-hosting and run full verification

**Files:**
- Modify: `docs/tutorials.md` (status header, stale JS marker where applicable, new examples/self-host sections)
- Modify: `docs/derived/adapters.md` (link to public example and deferred-language note)
- Modify: `docs/derived/onboarding.md` (fresh checkout example command pointer)
- Modify: `README.md` (Where to Start pointer to examples)
- Modify: `docs/plans/next-gen-orchestrator/PLAN.md` (§9 D78 open item progress note)
- Modify: `.agents/memorys/status.md` (D78 open item progress note)

**Interfaces:**
- Consumes: example workspace commands from Tasks 1-3 and existing docs validation.
- Produces: user-facing tutorial for the example workspace and the root dogfood workflow.

- [x] **Step 1: Update tutorial content**

In `docs/tutorials.md`:
- refresh the stale status intro (do not claim unpassed gates; state current local gate/phase state consistent with `.agents/memorys/status.md`);
- add a section "Polyglot Example Workspace (C/C++, Rust, C#, Python, JS/TS)" with commands for `list`/`plan` and per-stack `build`/`test`, prerequisites, fake-tool test note, and deferred-language note;
- add a section "Self-Hosting Dogfood Configuration" explaining root `polyorch.toml`, `provider = "system"` non-hermetic limitation, and `polyorch --manifest polyorch.toml plan target:self --json`;
- fix the stale JS "not shipped yet" wording if kept in `docs/tutorials.md`/`docs/derived/cli.md`; ensure `check-doc-examples.py` passes (its contradiction/future-phase rules must not be weakened).

In `docs/derived/adapters.md`, add a short pointer to `examples/tutorial/` and retain the statement that the four deferred language public examples are later scope. In `docs/derived/onboarding.md` and `README.md`, add one command-level pointer without duplicating the tutorial.

In `PLAN.md` §9 and `.agents/memorys/status.md`, record that D78 examples/self-host scope is landed while the executable TUI track remains pending (or mark complete only if the TUI plan is also complete).

- [x] **Step 2: Verify docs and full workspace gates**

Run:
```bash
python3 scripts/ci/check-doc-examples.py --self-test && python3 scripts/ci/check-doc-examples.py
python3 scripts/check-docs-links.py --self-test && python3 scripts/check-docs-links.py
python3 scripts/check-conventions.py
python3 scripts/agents/agents-cli.py sync && python3 scripts/agents/agents-cli.py check
python3 scripts/context-budget-check.py
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
bash scripts/check.sh --strict
bash scripts/ci/run-lane.sh fast
bash scripts/ci/run-lane.sh integration
```
Expected: all PASS; no gate weakened.

- [x] **Step 3: Commit**

```bash
git add docs README.md .agents/memorys/status.md .agents/memorys/decisions/INDEX.md AGENTS.md docs/governance/CONTEXT-BUDGET.md
git commit -s -m "docs(examples): document five-stack examples and self-host"
```
