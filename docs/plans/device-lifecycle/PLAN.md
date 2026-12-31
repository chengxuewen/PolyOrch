# Device and Simulator Lifecycle Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use `parallel-subagent-delivery`
> (recommended, multi-task dispatch) or `executing-plans` (inline) to implement this
> plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **Status: adjudicated 2026-12-30 (22/22 rulings user-adjudicated one by one after
> live primary-source research, a first 5-role expert panel review and a second
> 5-role re-review; rulings 17-22 resolve panel Blocking/High and re-review
> findings); single plan, multi-phase P1-P4; implementation started 2026-12-30
> (P1 core slice + P2/P3 CLI/provider commands landed locally: config/schema incl.
> address/provision, artifact mapping/bundle validation, device model/diagnostics
> registry, host lease/detached spawn, Android/iOS providers, device list/start/
> stop/install/run/stop-app/logs/uninstall/forward/create/delete/erase/pair/connect
> CLI, run records/provenance, doctor --devices, derived devices doc; fake-tool CLI
> tests incl. P2/P3 integration and iOS fake-xcrun; TUI slice A landed locally:
> device exec request/argv (`--device`/`--confirm`), NDJSON device events, device
> action registry/palette + target-scoped session override + Run on device PTY
> success/cancel; TUI slices B/C landed locally: Devices section/static metadata,
> target Device Details block, session switching/static compatibility, refresh
> scoping (`F5`/Ctrl-R/`view.refresh` only query inventory in device context),
> `--plain` hides Devices, device chooser modal, confirm + revalidation + `--confirm`,
> disabled `device pair` palette entry, startup zero device tool calls, frozen/empty/
> error/compact/mouse PTY coverage; hardening landed locally: chooser F5/Ctrl-R
> pending-action PTY, start/uninstall/erase/delete PTY, output bounds/control
> escaping/secret redaction sentinel, iOS physical capability+signing fake-xcrun,
> device events/query/provenance schema fixtures/goldens, opt-in real-lane read-only
> checks; remaining P1/P2/P3 contract hardening/tests pending).** This plan
> records the diagnosis, research, owner rulings, panel remediation, detailed
> contracts, phase boundaries and implementation tasks for local-device deployment,
> run and lifecycle operations. No product code, schema, config, CLI/TUI behavior,
> test or gate has been changed by this document. No commit, push, release or
> platform-CI claim is implied.

**Goal:** Give PolyOrch an explicit, scriptable device layer over official Android and
Apple command-line tools: declare logical devices in closed TOML, resolve them against
real host devices without implicit fallback, and run install / launch / stop / power
lifecycle operations with honest safety tiers, per-device locking and actionable
diagnostics — delivered as one plan across independently shippable phases P1-P4.

**Architecture:** Add one built-in **device face** (a fifth orthogonal extension face,
implemented as compiled Rust providers) that never reimplements native device
protocols. Static `[devices.<id>]` profiles describe host-attached simulators/emulators
and physical devices; `[targets.<id>.device]` declares the target's installable
artifact `{ kind, verb, ref }`, app identity and optional launch component. Every
`device` command is explicit: `plan`/`--dry-run` stays static, `--frozen` rejects every
device command, and runtime discovery is a per-command query over official tools.
Providers for Android (`adb`, `emulator`, `avdmanager`) and Apple (`xcrun simctl`,
`xcrun devicectl`) share one normalized state/identity/capability model, one
per-device host lease, one diagnostic registry and one CLI/TUI surface. Device tools
resolve through an explicit `[devices.<id>].env` binding (or `[defaults].env`) clean
PATH, with optional typed `sdk_root`/`developer_dir` fields for non-default SDK/Xcode
locations, never ambient host env fallback. No daemon, no plugin-protocol change, no
third-party device library, no cloud/remote-host execution.

**Tech Stack:** Rust workspace (`polyorch-config`, `polyorch-core`,
`polyorch-adapters`, `polyorch-cli`), closed TOML schema v1, versioned JSON schemas /
diagnostics registry / golden fixtures, task-provided fake native tools for deterministic
contract tests, optional real Android/iOS lanes for local evidence. No new runtime
dependency is expected; host-wide locking uses `libc::flock` already available to
`polyorch-core` (Unix hosts only in P1; non-Unix hosts fail closed with a diagnostic
until a later ruling). Device serialization uses the host lease only; no scheduler
resource-node change is made in this plan (Ruling 21).

**Spec:** This document (`Target Design`, `Detailed Contracts`, and the adjudication
ledger below) is the design spec for the implementation tasks.

## Global Constraints

- All artifacts are English (C4); Chinese only in AI chat, `.omo/` plans and
  `README_zh.md`.
- Config stays closed static TOML; unknown keys, free-form metadata, conditions and
  implicit provider/mode fallback fail validation with stable diagnostics. Every
  identifier/address/flag/selector/provision value has a closed grammar or allowed-value
  list; config strings are validated as untrusted input before reaching any native argv
  or device shell; no value may start with `-`, contain `/` where not explicitly allowed,
  control characters, shell metacharacters or `..` segments.
- Existing verbs keep their meanings: `deploy` is external publish/push (confirm,
  secret allowlist, `--frozen` rejected), `install` materializes a local prefix, `run`
  executes a host adapter/task; none is overloaded for devices.
- Native tools are authoritative; PolyOrch wraps them but never implements device
  protocols, signing, SDK/image download, or pairing trust bootstrap itself.
- Only official tools are built-in backends in P1-P3: Android SDK CLI tools and Xcode
  command-line tools. No `libimobiledevice`, `ios-deploy`, `iproxy`, or other
  third-party binaries are invoked.
- Device tools resolve from the declared env binding's clean PATH (profile `env` ->
  `[defaults].env`); no ambient host PATH/SDK env fallback. Optional `sdk_root`
  (Android only) and `developer_dir` (iOS only) fields supply non-default SDK/Xcode
  roots and are injected only into device child env (`ANDROID_HOME`/`ANDROID_SDK_ROOT`,
  `DEVELOPER_DIR`); when omitted, derivation from resolved tool real paths (Android) or
  the system `xcode-select` result (iOS) applies. The `system` env binding is the
  explicit way to use host-installed tools; it must be declared as `[env.<id>]` with
  `provider = "system"` (not a reserved implicit id). Global `--env`/`--toolchain`
  flags affect only target build prerequisites of device `install`/`run`, never device
  tool resolution; they are accepted but have no effect on `device list/start/stop/
  stop-app` (documented).
- Installable artifacts are explicitly declared as `{ kind = "apk" | "app", verb =
  "build" | "pack", ref = "..." }`; binding kinds map to internal artifact kinds
  (`apk` -> `android-apk`, `app` -> `ios-app`); core artifact collection supports single
  APK files and `.app` directory bundles (depth <=8, entries <=4096, total bytes <=4
  GiB, rejecting special files/symlinks escaping the bundle), stable refs accepting
  path-shaped artifact ids, exact matching against the producer verb run's artifact
  records, and fail-closed missing/duplicate/mismatch handling.
- No daemon, watcher, background service, plugin-protocol change, or remote-host/cloud
  device farm in this plan; P4 is trigger-gated and claims nothing now.
- Device observations (serial numbers, UDIDs, resolved availability, installed state)
  never enter `polyorch.lock`, `planDigest`, artifact identity or cache keys. Raw
  serials/UDIDs may appear only in owner-only local `provenance.json` and explicit
  `--json` query/diagnostic fields (bounded/escaped); events, NDJSON task events and
  human logs carry profile id/provider/kind only. Secret values never appear anywhere.
- `plan` / `--dry-run` never invoke device tools, start vendor daemons, write device
  state, create run records or emit secret values. `--frozen` rejects every `device`
  command, including read-only queries; plain `doctor` never invokes device tools
  (`doctor --devices` is the explicit P3 opt-in and is rejected under
  `--frozen`/`--dry-run`). `device list` is an explicit query that may start vendor
  daemons but writes no workspace files/run records; dry-run also writes nothing.
- Destructive operations (`device stop`, `device uninstall`, `device delete`,
  `device erase`, and any future destructive device action) require CLI `--confirm`
  (no implicit TTY prompt; missing flag fails closed) or the existing TUI confirmation
  behavior (`Y/Enter` confirm, `N/Esc` cancel; after TUI confirmation the worker receives
  `--confirm`); non-interactive/`--json`/CI invocations without `--confirm` fail closed.
- Cancellation and failure never auto-retry side-effecting device operations; a device
  started by PolyOrch is spawned detached (new session/process group, stdin null, no
  `PR_SET_PDEATHSIG`, no subreaper/reaping/terminate-tree ownership) and survives
  PolyOrch exit/cancel. Detached native console stdout/stderr go to an owner-only
  append-only raw log file (never an inherited pipe) that is explicitly exempt from
  D98 redaction/bounding (documented raw native output; mode 0600, `O_NOFOLLOW|
  O_CLOEXEC`, no active size cap; manual run-dir cleanup).
- All captured (non-detached) provider stdout/stderr, diagnostics and provenance are
  bounded, control-character escaped and sanitized through existing D98 redaction in
  P1+; D98 redacts only registered literal secrets (not arbitrary device log content).
  Native textual output uses documented bounded line grammars; any cap overflow fails
  closed with `POLYORCH_DEVICE_OPERATION_FAILED` (never truncate inventory/status,
  which could hide a second match). Only `devicectl --json-output` is parsed as
  structured JSON.
- Paths/state written by PolyOrch stay workspace-confined or in a private per-UID
  host-wide advisory lock directory; lock filenames are `sha256(canonical identity)`
  hex under the checked directory fd (never raw identity), files never unlinked; temp
  files use private O_EXCL/0600 creation, RAII cleanup on normal/error returns and
  best-effort signal cleanup after terminating/waiting for the child (SIGKILL residual
  documented as bounded/owner-only).
- Every new capability carries deterministic fake-tool tests, negative proofs and
  updated docs/schema/diagnostics/query/events/goldens in the same task; real-device
  evidence is optional and honestly labelled. "Strict gate" means
  `cargo test --workspace --locked` plus `bash scripts/check.sh --strict` (existing
  leg set; no new device-tool dependency).

## Review Focus

1. **Hotplug race:** device disappears or switches to `offline`/`unauthorized` between
   resolution and install/launch; the operation must fail with a device-state diagnostic
   without partial silent retry; resolved identity/state must be revalidated after lock.
2. **Ambiguous selection:** profile match rule sees 0 or more than 1 device; command must
   fail closed with candidate details rather than picking the first device.
3. **Plan/frozen purity:** invoking `polyorch plan ...` or any `polyorch device ...`
   with `--frozen`, or plain `polyorch doctor`, must not start `adb`/CoreSimulator or
   write workspace/vendor state; `device list`/dry-run create no run records.
4. **Cross-process contention:** two PolyOrch invocations target the same resolved
   device; second must wait boundedly or fail with a locked diagnostic, and must release
   the lock on cancel/crash; lock filename hashed, never raw identity.
5. **Boot timeout/cancel:** simulator/emulator does not finish booting or user cancels;
   command reports timeout/cancel truthfully, leaves started device running, releases
   locks, and does not hang.
6. **Wrong device or artifact:** wrong artifact kind/verb/ref, unresolved artifact,
   iOS profile with Android APK, or wrong `app_id`/`activity` must fail before touching
   a device where possible, with a clear diagnostic.
7. **Unauthorized/signing missing:** Android USB debugging not authorized, iOS device
   not paired/Developer Mode/signing not ready; errors must be distinct and actionable.
8. **Detached emulator ownership:** `device start` process outlives PolyOrch (no
   PDEATHSIG/reaping); its raw log file stays writable after parent exit (mode/symlink
   checked, explicitly unredacted); `device stop` targets the declared identity and is
   idempotent when already stopped.
9. **Lock path safety:** per-UID host lock directory has owner/mode/no-symlink checks,
   hashed lock filenames, lock files are never unlinked, and unsafe ownership/path
   conditions fail closed.
10. **Real-tool output drift:** fake-tool tests pass but a real `adb`/`simctl`/
    `devicectl` version differs (JSON shape, option names, exit text); providers must
    parse documented/versioned output, fail closed on overflow/malformed output, and
    real-lane evidence must record tool versions and known limits.
11. **Session device switch:** switching a device while an app target is selected must
    affect only that target's next invocation in the current TUI session; it must not
    mutate `polyorch.toml`, another target's selection, or an in-flight execution, and
    incompatible profiles must be disabled with a reason rather than hidden.
12. **Pairing-code confidentiality:** default pairing must not place the code in any
    PolyOrch argv/log/provenance/screen; explicit `--pair-code-stdin` may pass it only
    to the native child argv with documented same-user visibility; TUI disables pairing.
13. **Artifact directory safety:** `.app` bundle collection/digest must enforce exact
    bounds, reject escaping symlinks/special files, and fail closed on malformed or
    ambiguous artifacts before any device command.

---

## Baseline and Research (2026-12-30)

### Repository baseline (first-hand)

- Existing four extension faces and capability-card model:
  [`../../derived/adapters.md`](../../derived/adapters.md) (`BuildAdapter`,
  `EnvProvider`, `DepProvider`, `ExecProvider`; capability-gated verbs; native tools
  authoritative; plugin protocol frozen at v1.0).
- Existing CLI meanings and **exit/status matrix** ([`../../derived/cli.md`](../../derived/cli.md)
  `:193-199`): `0` success; `1` build/test/task failure, timeout, cancellation, internal;
  `2` usage/config/schema/lock/frozen/tool-missing/platform-prerequisite unmet/invalid
  plugin; `3` valid canonical platform/target unsupported by current PolyOrch capability
  with no task executed. `deploy` requires `--confirm` and rejects `--frozen`; `install`
  materializes a local prefix; `run` executes the adapter/action `run` verb or task.
  Namespace commands: `env show`, `env install`, `deps install`, `fs copy`, `mcp usage`.
- Static closed schema v1 top-level tables: `[workspace]`, `[defaults]`,
  `[targets.<id>]`, `[env.<id>]`, `[deps.<id>]`, `[exec.<id>]`,
  `[platform_sets.<id>]`, `[tasks.<id>]`, `[plugins.<id>]`, `[actions.<id>]`,
  `[targets.<id>.actions.<verb>]`, `[bundles.<id>]`; existing id grammar
  `^[a-z][a-z0-9_-]*$`; target env resolution requires profile env -> `[defaults].env`
  (`crates/polyorch-config/src/lib.rs:1474-1497`). `EnvBinding` has no arbitrary env-value
  fields (`crates/polyorch-config/src/lib.rs:386-394`); provider env activation allowlist
  has no `ANDROID_HOME`/`JAVA_HOME`/`DEVELOPER_DIR` (`crates/polyorch-providers/src/lib.rs:926-954`);
  `system` provider forwards only PATH/HOME/CARGO_HOME/RUSTUP_HOME/VCPKG_ROOT
  (`crates/polyorch-providers/src/system.rs:57-98`).
- Platform identifiers include `android-arm64` and `ios-arm64`; targets support
  `requires_host` (`docs/plans/next-gen-orchestrator/DESIGN.md` §3 platform slice).
- Existing artifact model: file collection caps at 200 files; adapters map `apk ->
  android-apk` (`crates/polyorch-adapters/src/language.rs:2356-2418`); CLI
  `output_artifacts` already records directory outputs with `kind:"directory"`,
  `id="artifact:<target>/<path>"` and `canonical_tree_digest` (`crates/polyorch-cli/src/run.rs:505-582`);
  artifact ids already allow path-shaped segments (`crates/polyorch-config/src/lib.rs:1072-1082`).
  Device binding needs explicit `android-apk`/`ios-app` mapping, directory-bundle
  classification and stable adapter refs.
- Existing execution uses process groups + `PR_SET_CHILD_SUBREAPER` + unconditional
  `PR_SET_PDEATHSIG(SIGKILL)` on spawn (`crates/polyorch-core/src/scheduler.rs:160-168,377-427`);
  detached device spawn must bypass both and use file-backed logs. Scheduler
  `conflict_reason` returns `unknown_outputs` for empty outputs before checking
  `resource_keys` (`crates/polyorch-core/src/parallel.rs:294-314`) — no scheduler change
  is made by this plan (Ruling 21).
- Run artifacts layout: `.polyorch/runs/<run-id>/events.ndjson`, `provenance.json`, and
  `logs/<safe-task-id>.stdout.log`/`.stderr.log` ([`../../derived/cli.md`](../../derived/cli.md));
  `docs/derived/cli.md:289-294` documents the TUI target action bar
  `[Configure C] [Build b] [Test t] [Pack p] [Run r] [Clean c] [Install i] [Deploy D]`;
  destructive confirmations use existing prompt-line `Y/Enter`/`N/Esc`
  (`crates/polyorch-cli/src/tui_fullscreen.rs:6728-6768`); TUI exec `effective_flags`
  injects session `--env`/`--toolchain` for all child executions
  (`tui_fullscreen.rs:2857-2866`, `tui_exec.rs:251-315`).
- Frozen schemas: `schemas/events.schema.json` requires `taskId` matching
  `^[a-z][a-z0-9_-]*$`, `kind` in `native|copy|link|exec|group|bundle|action`, `verb`
  in the eight target verbs, and `runStarted.planDigest` sha256
  (`schemas/events.schema.json:35-38,60-68,206-246`); `schemas/query.schema.json` is
  closed (`additionalProperties:false`); `schemas/diagnostics.json` registry tooling
  `scripts/ci/check-diagnostics.py` hardcodes allowed areas (`AREA_RE`/`CODE_RE`/
  `OWNER` without DEVICE, `:12-13,250-253`) and must be extended for new codes.
- Workspace local state uses `.polyorch/local-state.json` / `.polyorch/state/` /
  `.polyorch/runs/<run-id>/`; host observations never enter `polyorch.lock`
  ([`../../architecture.md`](../../architecture.md)).
- Named platform CI runners (Linux arm64, macOS x64/arm64, Windows x64) remain deferred
  in `.agents/memorys/status.md`. This machine has no `adb`, `emulator` or `xcrun`
  (`command -v` checked 2026-12-30), so real-device verification can only be an
  optional lane in this environment.

### External primary-source research (live-web, 2026-12-30)

| Project | Relevant practice | Evidence caliber |
|---|---|---|
| Qt Creator | Kits combine toolchain/device; Build / Deploy / Run configurations separate; Run defaults to build+deploy+run with "Run Without Deployment"; Android integration uses `adb` for deploy/run/logs; iOS simulator starts automatically when run; iOS device requires Xcode-configured team/provisioning; SDK setup and AVD creation are separate IDE features; Remote Linux uses SSH/SFTP device type; auto-detects USB-connected devices and Xcode-configured iOS devices | Official docs pages read: `doc.qt.io/qtcreator/creator-reference-devices.html`, `creator-developing-android.html`, `creator-running-targets.html`, `creator-how-to-test-on-ios-simulator.html`, `creator-how-to-connect-ios-devices.html`; official-doc search snippets: `creator-how-to-connect-b2qt.html`, `creator-how-to-set-android-preferences.html`, `creator-how-to-create-avd.html`, `creator-deployment-embedded-linux.html` |
| Android CLI / adb | `android install` installs without launch (delta install faster than adb); `android run` deploys+launches, default main activity from manifest with `--activity` override; `android emulator list/start/stop` (`start` blocks until fully booted); `android sdk` manages SDK packages; `adb` client auto-starts server and creates `~/.android/adbkey`; Android 11+ wireless debugging uses `adb pair`/`adb connect`; `adb pair HOST[:PORT] [PAIRING CODE]` accepts optional code/interactive prompt; `ANDROID_HOME` is the SDK root env, `ANDROID_SDK_ROOT` deprecated; AVD create/remove via `avdmanager`; clearing AVD data is `-wipe-data` on emulator start or AVD Manager Wipe Data | Official docs pages read: `developer.android.com/tools/agents/android-cli/commands/{emulator,emulator.md.txt,install.md.txt,run.md.txt}`; official-doc search snippets: `developer.android.com/tools/adb`, `tools/variables`, `tools/avdmanager`, `studio/run/managing-avds`, `studio/run/emulator-commandline`, `tools/agents/android-cli/commands` index; community/adb_wifi snippets for interactive pairing |
| Apple / Xcode | `simctl` starts/manages simulators (`boot`, `bootstatus -b` blocks, `install`, `launch`, `terminate`, `shutdown`, `create`, `erase`, `delete`); `devicectl` pairs physical devices, lists devices, installs apps, launches by bundle id/path, supports versioned `--json-output` (Apple warns scripts not to parse terminal text); `.app` bundles live under `BUILT_PRODUCTS_DIR`; `xcrun` uses `xcode-select`, overridable per command by `DEVELOPER_DIR`; physical device needs unlock/pairing/Developer Mode and Xcode signing/provisioning | Official docs page read: `developer.apple.com/documentation/xcode/interacting-with-devices-using-the-command-line`; official-doc search snippets: `documentation/xcode/build-settings-reference`, `xcode-select(1)`/`xcrun(1)` manuals; community snippets for `simctl bootstatus -b` and create/erase/delete |
| Third-party iOS helpers | `libimobiledevice` provides `idevicesyslog` (relay device syslog) and proxy tools used for logs/port forwarding not covered by Apple's CLI docs | Official project docs/man pages, search-snippet level (`libimobiledevice.org/docs/libimobiledevice/latest`, `idevicesyslog.1`) |
| CI device runners / device leases | Real Android emulator CI typically requires a Linux runner with KVM hardware acceleration (or macOS runner); iOS simulators require macOS runners; device-sharing CI tools use per-device brokers or machine-wide `flock` leases/wait queues rather than build-scheduler resource keys | Community/marketplace search snippets (`github.com/ReactiveCircus/android-emulator-runner`, CI guides, SAIR/RoboRanch/lease scripts, 2026-12-30) |

### Expert-panel review remediation (2026-12-30)

A first 5-role read-only panel (Correctness, Evidence, Security, TUI/UX, Operations)
reviewed the 16-ruling revision and produced 52 raw findings (1 Blocking, 12 High, 10
Medium, 5 Low after merge). Rulings 17-19 and the 19-ruling revision addressed those.
A second 5-role re-review of the 19-ruling revision returned **5/5 Approve with
findings** (no Blocking; 8 High, 15 Medium, 6 Low after merge). Rulings 20-22 and this
revision address the re-review findings: diagnostics area/owner registration, exit-code
alignment with `cli.md`, closed selector/provision grammars + hashed lock filenames,
detached raw-log exemption/no PDEATHSIG, events schema task-id/kind/planDigest
extension, artifact kind mapping/run.rs collection/ref grammar, explicit
`sdk_root`/`developer_dir` fields, TUI env-forwarding scope, exact device `.app` bounds,
pairing TUI disable/TTY-only, pair/connect platform contracts, Android erase
boot-wipe-stop, lease-only serialization (no scheduler node), JSON/run-record shapes,
state×action/refresh/confirm/session rules, mockup/doc wording.

## Adjudication Ledger (2026-12-30, 22/22 user-adjudicated one by one)

All rulings were presented one at a time in plain language with options, pros/cons,
primary sources, impact and recommendation, and adopted as follows. Rulings 5, 11, 13
and 22 are read together: P1 remains "reuse existing devices"; the single plan covers
the full capability set across phases. Rulings 17-19 followed the first panel;
rulings 20-22 followed the second re-review.

| # | Area | Ruling | Key note |
|---|---|---|---|
| 1 | Scope boundary | **A** | Local-host direct devices only (simulators/emulators, USB and LAN-wireless physical devices). Devices attached to another host / cloud device farms are out of scope for this plan (separate future track). |
| 2 | Integration layer | **A** | New built-in device face + compact `device` CLI; providers wrap official native tools. Third-party devices use `[actions]` as escape hatch; frozen plugin protocol is unchanged; optional plugin/remote ecosystem is P4 trigger-gated. |
| 3 | CLI naming | **A** | `device` namespace (`list`, `start`, `stop`, `install`, `run`, `stop-app`); existing `deploy`/`install`/`run` keep current semantics. Later phases extend the same namespace. |
| 4 | Discovery / preconfiguration / switching | **A** | Static logical `[devices.<id>]` profiles + runtime-resolved inventory; unique match or fail closed (0 or >1 matches list candidates); no silent default/ambient current device; per-invocation `--device <id>` override and session-only TUI switch; no daemon/watcher, hotplug handled per command. |
| 5 | P1 provisioning boundary | **A** | P1 declares and reuses existing devices: no AVD/simulator creation, no SDK/system-image/runtime downloads, no pairing, no signing management; missing prerequisites fail with actionable hints. (Extended by rulings 11, 13, 19 and 22 for later phases.) |
| 6 | App identity and artifact | **A** | Explicit typed binding: artifact selector, `app_id` (Android package / iOS bundle id), optional Android launch component; no manifest inference for selection; validate artifact/app identity before touching devices. |
| 7 | Config shape | **A** | Two closed tables: `[devices.<id>]` device profiles and `[targets.<id>.device]` app binding; `--device <id>` overrides the target's default device; absence of target binding forbids device app actions. |
| 8 | Safety tiers | **A** | `plan`/`--dry-run` static only (no device tools, no run records); `device list` is explicit query with documented vendor-daemon side effects (no run records/workspace writes); `--frozen` rejects all `device` commands; `device stop` and later destructive operations (`uninstall`, `delete`, `erase`) require `--confirm`/TUI confirmation, non-interactive without confirm fails closed; `start`/`install`/`run`/`stop-app` need explicit command only. |
| 9 | Lifecycle semantics | **A** | `device start/stop` idempotent; start detaches and waits up to bounded timeout (default 300 s, configurable per profile); cancel stops waiting only and does not kill device; no automatic retry of side-effecting operations; `stop-app` stops app only; `device stop` stops device/simulator only; device survives PolyOrch exit. |
| 10 | Concurrency model | **A** | Per-device exclusive host lease keyed by stable provider+device identity (`libc::flock`, crash auto-release); same device serialized, distinct devices/processes parallel; no shared CPU jobserver tokens or native parallel env; confirmation before lock acquisition. **Amended by Ruling 21:** scheduler resource-key integration is deferred; host lease is the sole serialization mechanism for now. |
| 11 | Operation scope and structure | **C** | Single plan document, multiple phases (`P1..Pn`), covering full device capability scope: core deploy/run/start/stop in P1; logs/uninstall/port-forward in P2; create/erase/pairing in P3; gated ecosystem follow-ups in P4. Ruling 5 stays the P1 boundary. |
| 12 | Phase decomposition | **A** | Capability-layered, both platforms per phase: **P1** core device face + Android/iOS providers; **P2** logs/uninstall/forward + TUI device UX; **P3** create/delete/erase/pair/connect + signing readiness checks; **P4** trigger-gated ecosystem (plugin face, remote host, signing/credential provider). |
| 13 | P3 preparation depth | **A** | P3 wraps device objects only (`create`/`delete`/`erase`, `pair`/`connect`) using already-installed SDK images/runtimes; signing stays in Xcode/Gradle with readiness diagnostics only; no SDK/image downloading, no certificate/profile management. |
| 14 | Tool boundary | **A** | Built-in backends use official native tools only; unsupported capabilities are declared in capability cards and fail closed with actionable diagnostics; third-party helpers are not built-in (users may use `[actions]`); no `libimobiledevice`/`iproxy`/`ios-deploy`. |
| 15 | Verification strategy | **A** | Workspace tests + strict gate run deterministic fake-tool contract/negative tests, schema/golden/diagnostic/doc checks; real Android/iOS lanes are optional scripts with visible SKIP/BLOCKED when tools/devices are unavailable; no new platform CI runner commitment or download/emulator dependency in strict gate. |
| 16 | TUI target/device workflow | **A** | Target-scoped session device override: selecting an app target shows its default or session device; `Change device` lists only artifact-compatible profiles (disabled with reason otherwise), selection is explicit and session-only, marked `(session)`/`(default)`, not written to config and preserved per target; `Run on device` is the primary device action mapping to `device run` (build prerequisites → resolve/lock → install → launch), with separate `Install on device`/`Stop app` actions; all existing target actions including `Run r` and host `Install i` remain unchanged; if no device is selected, app actions prompt an explicit chooser; switching is disabled during execution; CLI parity remains `--device <id>`. |
| 17 | Artifact binding contract | **A** | `[targets.<id>.device].artifact` becomes a closed table `{ kind = "apk" \| "app", verb = "build" \| "pack", ref = "<artifact selector>" }`; binding kinds map to internal kinds `apk`→`android-apk` and `app`→`ios-app`; core/CLI artifact collection supports `.app` directory bundles with exact bounds and stable refs accepting path-shaped ids; `device install/run` runs declared verb prerequisites first, matches exactly one artifact of declared kind/ref, fails closed before device access; TUI/dry-run compatibility uses static `kind` only (apk→Android, app→iOS). |
| 18 | Device tool environment | **A** | `[devices.<id>]` adds optional `env = "<env-id>"`, resolved profile env -> `[defaults].env` and required (same binding rules as targets); device tools resolve from that binding's clean PATH only (explicit declared `[env.<id>] provider = "system"` uses host SDK/Xcode tools); no ambient host PATH fallback; missing env/tool gives config/tool diagnostic; fake-tool tests inject PATH via env binding. **Amended by Ruling 20:** optional typed `sdk_root` (Android) and `developer_dir` (iOS) fields supply non-default SDK/Xcode roots; otherwise derive from resolved tool real path / system xcode-select. |
| 19 | Pairing-code input flow | **C** | Default `device pair` requires TTY and delegates to the native interactive prompt (`adb pair <address>` / `devicectl manage pair`); PolyOrch never reads or passes the pairing code in the default path (never in PolyOrch argv/env/config/log/provenance/lock/screen; TUI has no code input field and disables pairing — CLI-only). Explicit `--pair-code-stdin` (CLI only; non-TTY allowed) reads a bounded 6-digit code from stdin and passes it only to the native child argv; docs/help/diagnostics disclose same-user process-list visibility; still forbidden in PolyOrch argv/env/config/log/provenance/lock/TUI history; buffer is not persisted and tests scan outputs with a sentinel code. |
| 20 | Device SDK / Xcode root | **A** | `[devices.<id>]` adds optional closed fields `sdk_root` (Android only) and `developer_dir` (iOS only): absolute host paths, no `..`/control chars/NUL, max 4096 chars, existence/readability checked at execution; injected only into device child env (`ANDROID_HOME`/`ANDROID_SDK_ROOT`, `DEVELOPER_DIR`), not ambient; when omitted derive Android SDK root from resolved `adb`/`emulator` real paths and use system `xcode-select` for iOS; docs warn these are host-specific paths. `env` still supplies PATH/clean env; global `--env`/`--toolchain` scope only to target build prerequisites. |
| 21 | Serialization representation | **A** | Drop scheduler `external_resource_only`/`device-profile` resource-key changes; device operations remain inline after build prerequisites; same-device serialization (in-process + cross-process) is enforced solely by the host-wide per-device advisory lease keyed by resolved identity (`sha256(identity)` lock filename); scheduler resource-key integration deferred until a real multi-device scheduled-action need exists. |
| 22 | Android erase | **B** | Android `device erase` is a bounded boot-wipe-stop flow: requires declared AVD in `stopped` state, `--confirm`, device lease; spawns detached `emulator -avd <name> -wipe-data -no-window` (no user boot_args), waits for AVD mapping + `sys.boot_completed=1` within `timeout_secs`, then `adb -s <serial> emu kill`; confirms stopped before success; timeout/cancel best-effort kill and report honest partial/possibly-running diagnostic; no AVD definition-file edits, no downloads; iOS simulator erase stays `xcrun simctl erase` stopped-only + confirm. |

---

## Target Design

### 1. Ownership and module boundaries

| Area | Owner | Files (planned) | Responsibility |
|---|---|---|---|
| Config schema & validation | `polyorch-config` | `src/lib.rs` (device tables), `schemas/polyorch.schema.json`, `tests/device_config.rs`, negative fixtures | Parse/validate `[devices.<id>]` (env/sdk_root/developer_dir/closed selectors), `[targets.<id>.device]` artifact table/app ids, P3 provision/address tables |
| Artifact model extension | `polyorch-core` / `polyorch-adapters` / `polyorch-cli` | artifact structs/collection in `crates/polyorch-core/src/`, `crates/polyorch-adapters/src/language.rs`, `crates/polyorch-cli/src/run.rs`, tests/fixtures | `apk`→`android-apk`, `app`→`ios-app` directory bundle collection (exact bounds), stable refs, safe traversal/digest, run-record lookup |
| Device model / state / resolution | `polyorch-core` | new `src/device.rs`, tests in-module + `tests/device_model.rs` | Profile resolution types, normalized state+freshness, capability card, identity, artifact binding resolution, host-platform seam, exit mapping |
| Locking / detached spawn | `polyorch-core` | new `src/device_lock.rs`, `src/scheduler.rs` (detached spawn seam only; no conflict-rule change), tests | Per-UID host advisory lock with hashed filenames, never unlink; detached spawn/no PDEATHSIG/no reaping/file-backed raw log |
| Native providers | `polyorch-adapters` | new `src/device/mod.rs`, `src/device/android.rs`, `src/device/ios.rs`, `tests/device_providers.rs` | Official-tool invocation with env+sdk_root/developer_dir, bounded parsing/sanitization/redaction, capability-gated operations, fake-tool boundary |
| CLI / TUI / docs / diagnostics | `polyorch-cli` + generated artifacts | `src/device.rs`, `src/main.rs`, `src/run.rs`, `src/tui_*` (P2), `docs/derived/devices.md`, `docs/derived/cli.md`, `docs/derived/adapters.md`, `docs/README.md`, `scripts/ci/check-diagnostics.py`, schemas/goldens | Command parsing, static plan/dry-run, safety tiers, exit codes, NDJSON/JSON output, provenance/events, TUI |
| Test plumbing | tests + scripts | `tests/fixtures/device/`, `scripts/ci/lanes/*`, optional `scripts/ci/test-device-real.sh`, `scripts/check.sh` docs only | Fake tool fixtures, negative proofs, optional real-device lane |

No new crate is introduced in P1; `polyorch-adapters` already depends on
`polyorch-core`/`polyorch-config`. P2/P3 extend the same modules; P4 is not implemented
without a new ruling. `scripts/ci/check-diagnostics.py` must accept `DEVICE` area/codes
(and owner task mapping) with self-test coverage before any `POLYORCH_DEVICE_*` code
passes the strict gate.

### 2. Configuration contract (closed TOML)

Top-level additions (validated by `polyorch-config`; existing configs unaffected):

```toml
[env.system]
provider = "system"

[devices.pixel_avd]
provider = "android"                 # "android" | "ios"
kind = "emulator"                    # android: "emulator"|"physical"; ios: "simulator"|"physical"
selector = { avd = "Pixel_8_API_35" }
env = "system"                       # optional; resolved profile env -> [defaults].env; required
sdk_root = "/opt/android-sdk"        # optional, Android only, absolute host path
boot_args = ["-no-window"]           # optional, android emulator only, allowlisted flags
timeout_secs = 300                   # optional, default 300, 1..=3600
# requires_host = "macos-arm64"      # optional, existing canonical platform id semantics

[devices.iphone_sim]
provider = "ios"
kind = "simulator"
selector = { match = { name = "iPhone 15", runtime = "iOS-17-5" } }
env = "system"
developer_dir = "/Applications/Xcode-16.app/Contents/Developer"  # optional, iOS only

# P3-only config additions (rejected by P1 schema):
# [devices.lab_phone]
# provider = "android"
# kind = "physical"
# selector = { match = { model = "Pixel 8", api_level = 35 } }
# env = "system"
# address = "10.0.0.7:37123"          # required for Android physical pair/connect; forbidden for iOS
# provision = { device = "pixel_8", system_image = "system-images;android-35;google_apis;x86_64" }

[targets.android_app]
adapter = "gradle"
package = "app"

[targets.android_app.device]
device = "pixel_avd"                 # optional default profile id; --device overrides
artifact = { kind = "apk", verb = "build", ref = "artifact:android_app/app-debug.apk" }
app_id = "com.example.app"
activity = ".MainActivity"           # optional, Android only; see composition rule
```

Validation rules (all closed; every failure has a negative fixture):

- `[devices.<id>]` P1 closed keys: `provider`, `kind`, `selector`, `env`, optional
  `boot_args`, optional `timeout_secs`, optional `requires_host`, optional `sdk_root`,
  optional `developer_dir`. P3 extends the closed key set with `address` and `provision`
  (P1 rejects them as unknown). Device id uses existing id grammar
  `^[a-z][a-z0-9_-]*$`.
- Provider/kind pairs: `android` + `emulator|physical`; `ios` + `simulator|physical`.
- `selector` closed shapes and exact grammars:
  - Android emulator `{ avd = "<name>" }`: `^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$` (no
    leading `.`/`-`, no `/`).
  - Android physical `{ serial = "<adb-serial>" }`:
    `^[A-Za-z0-9][A-Za-z0-9._:\[\]-]{0,63}$` (no leading `-`); or
    `{ match = { model = "<model>", api_level = <int 1..=100> } }` (at least one
    field); `model` `^[A-Za-z0-9][A-Za-z0-9_. +()-]{0,127}$` (compared with native
    model after replacing spaces with `_`, case-sensitive).
  - iOS simulator `{ udid = "<uuid>" }` or `{ match = { name = "...", runtime = "..." } }`;
    `udid` canonical UUID `^[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}$`;
    `name` `^[A-Za-z0-9][A-Za-z0-9_. +()-]{0,127}$`; `runtime`
    `^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$` (matched after stripping
    `com.apple.CoreSimulator.SimRuntime.` prefix on both sides).
  - iOS physical `{ udid = "<uuid>" }` or
    `{ match = { name = "...", os_version = "..." } }`; `os_version`
    `^[A-Za-z0-9][A-Za-z0-9._-]{0,31}$`.
  - Exact and `match` cannot be mixed; empty match table, duplicate/unknown keys,
    whitespace/control chars, leading `-`, `..`/`/` where not allowed and values over
    limits fail validation. P3 `address`: strict `host:port` (hostname/IPv4 or
    bracketed IPv6 + decimal port 1..=65535, total <=255 chars, no whitespace/control/
    leading `-`); forbidden for iOS profiles; required at command time for Android
    physical `pair`/`connect` (missing -> `POLYORCH_DEVICE_ADDRESS_REQUIRED`).
- `env`: optional string id; resolved via `resolve_required_binding` profile env ->
  `[defaults].env`; unknown/missing binding fails config validation. Scripts/examples
  must declare `[env.<id>] provider = "system"` explicitly when using host tools.
- `sdk_root` (Android only) / `developer_dir` (iOS only): optional absolute path
  strings (must start `/`, no `..` segments, no control/NUL, max 4096 chars; provider
  mismatch or relative path fails config validation; existence/readability checked at
  execution with clear diagnostic). They are injected only into device child env
  (`ANDROID_HOME`/`ANDROID_SDK_ROOT` or `DEVELOPER_DIR`) and never read from ambient
  env.
- `boot_args`: allowed only for Android emulator; bounded allowlist only:
  `-no-window`, `-no-boot-anim`, `-no-snapshot`, `-no-snapshot-save`,
  `-no-snapshot-load`, `-no-audio`; max 8 unique entries; any other flag/value/control
  char fails validation (no `-avd`, `-port`, `-qemu`, `-writable-system`, `-selinux`,
  `-system`, `-data`, `-kernel`, `-netfast`, `-netspeed`, `-netdelay`, `-wipe-data`).
- `timeout_secs` integer 1..=3600 (default 300); `requires_host` canonical existing
  platform id.
- P3 `provision` closed table (emulator/simulator only; required for `device create`):
  Android emulator `{ device = "<avd-device-profile>", system_image = "<package>" }`
  with `device` `^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$`, `system_image`
  `^[A-Za-z0-9][A-Za-z0-9._;:-]{0,127}$`; iOS simulator
  `{ device_type = "<simctl-type>", runtime = "<runtime-id>" }` with `device_type`
  `^[A-Za-z0-9][A-Za-z0-9 ._-]{0,127}$`, `runtime`
  `^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$`; unknown keys/values fail; no downloads.
- `[targets.<id>.device]` closed keys: optional `device` (existing `[devices.<id>]`),
  required `artifact` closed table:
  - `kind` required `"apk" | "app"`;
  - `verb` required `"build" | "pack"` (must be declared on target);
  - `ref` required `artifact:<target>/<artifact-id>` or bare `<artifact-id>`; artifact
    id grammar is path-shaped segment list
    `^[A-Za-z0-9_.-]+(/[A-Za-z0-9_.-]+)*$` with no empty/`.`/`..` segments and no
    leading `-`; target part must match binding target;
  - `app_id` required
    `^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z][A-Za-z0-9_]*)+$`, max 255 chars;
  - optional `activity` Android only, allowed forms: relative
    `^\.[A-Za-z_][A-Za-z0-9_$]*(\.[A-Za-z_][A-Za-z0-9_$]*)*$` or full
    `<app_id>/<component>` where the left side equals `app_id` and `<component>` matches
    `^[A-Za-z_][A-Za-z0-9_$]*(\.[A-Za-z_][A-Za-z0-9_$]*)*$`; max 255 chars; bare
    class without `.`/slash rejected; cross-package component rejected; `activity` on
    iOS fails before tools/at config use.
- Static compatibility mapping: `kind == "apk"` only with Android provider;
  `kind == "app"` only with iOS provider; artifact ref/verb existence validated
  statically; artifact presence/type/digest validated after running the declared verb
  and before any device tool call.
- No other new config keys; no conditions/interpolation/free-form metadata.

### 3. Artifact contract

- Binding kinds map to internal artifact kinds: `apk` <-> `android-apk` (single file);
  `app` <-> `ios-app` (directory bundle). Existing file artifacts keep current kinds
  (`apk -> android-apk`); existing directory outputs classified as `ios-app` when they
  are `.app` bundles produced for an iOS/allowed bundle artifact (classification
  implemented in `polyorch-adapters`/`polyorch-cli/src/run.rs` `output_artifacts`,
  merging existing `directory` kind handling without breaking existing workspace
  artifact/golden behavior). Adapters emit stable artifact refs
  (`artifact:<target>/<artifact-id>`) pinned by fixtures; the example
  `artifact:android_app/app-debug.apk` is illustrative and must match the gradle/xcode
  fixture ids agreed in P1-2/P1-5/P1-6.
- `.app` directory bundle collection bounds: max depth 8, max 4096 entries (files +
  directories), max total bytes 4 GiB; reject symlinks escaping the bundle, symlinked
  directories, special files (FIFO/socket/device), NUL/control path names; deterministic
  core-computed content digest; existing 200-file scan cap remains for non-bundle
  artifact scans (bundle collection uses the explicit bundle limits above).
- `device install/run` execution order: static config/binding validation -> run declared
  `artifact.verb` with existing prerequisite DAG -> resolve artifacts from that run's
  records matching `ref` and mapped kind -> require exactly one and validate file/dir
  type + digest -> then query/resolve device -> acquire lease -> revalidate -> install/
  launch. Failures before device access:
  `POLYORCH_DEVICE_ARTIFACT_NOT_FOUND`, `POLYORCH_DEVICE_ARTIFACT_AMBIGUOUS`,
  `POLYORCH_DEVICE_ARTIFACT_MISMATCH` (both exit 2 per existing prerequisite-unmet
  matrix); no device tool is invoked when artifact validation fails.
- `device stop-app`/`device uninstall` do not run build prerequisites (need only
  binding/app_id and static validation); `device run` always runs declared verb
  prerequisites (no up-to-date skip/cache in P1).

### 4. Identity, resolution, state, switching and hotplug

- **Identity:** canonical device identity string is provider-scoped:
  `android:emulator:<avd-name>`, `android:physical:<adb-serial>`,
  `ios:simulator:<udid>`, `ios:physical:<udid>`. Host lease filenames are
  `sha256("polyorch-device:" + canonical identity)` lowercase hex (64 bytes) under the
  checked per-UID lock directory; raw identity is never used as a path component.
- **Resolution order for app operations:** validate config/binding/artifact kind/env
  statically -> run declared artifact verb prerequisites -> resolve/validate artifact
  records -> query only the selected provider via its env binding (+ sdk_root/
  developer_dir if set) -> resolve profile to exactly one device (exact or unique match;
  0/multiple fail closed) -> acquire device lease -> revalidate identity + readiness/
  state (and preconditions) -> execute -> release. `device start/stop` resolve/lock
  before mutation; confirmation happens before lock acquisition; after confirmation the
  worker revalidates the resolved identity/state before mutating.
- **Normalized state set:** `ready`, `stopped`, `booting`, `offline`, `unauthorized`,
  `unpaired`, `not_found`, `unknown`, `unsupported_host`, `unsupported_capability`,
  with freshness metadata (`lastQueried`, `stale`). Mappings: Android AVD present in
  `emulator -list-avds` but not running -> `stopped`; AVD absent from `-list-avds` ->
  `not_found`; physical missing -> `not_found`; iOS `Shutdown` -> `stopped`; simulator
  device missing -> `not_found`; never queried / after config/profile reload -> `unknown`
  (`stale: true`); non-macOS iOS -> `unsupported_host`. No time-based freshness expiry:
  every execution ignores cached TUI/status state and re-queries at operation time.
- **Operation preconditions:** app `install`/`run`/`stop-app` require resolved state
  `ready`; `stopped`/`booting` -> `POLYORCH_DEVICE_NOT_READY` (exit 2, hint
  `device start`); `offline`/`unauthorized`/`unpaired`/`not_found` use their specific
  diagnostics (exit 2). `device start`: `stopped` -> start; `ready` -> idempotent no-op;
  `booting` -> wait bounded; `not_found` -> fail; physical -> unsupported (exit 3).
  `device stop`: identifiable simulator/emulator `ready`/`booting` -> stop; `stopped` ->
  no-op success; physical -> unsupported (exit 3). `stop-app` when app not running ->
  provider-native result or `POLYORCH_DEVICE_APP_NOT_RUNNING` (exit 2) where tool
  reports it. Unknown/stale state never blocks selection; execution re-resolves.
- **`device list` semantics:** grammar
  `polyorch device list [--device <device-id>] [--json]`; without `--device` reports
  each declared profile with per-profile state; unsupported-host profiles report
  `unsupported_host` inside the listing (exit 0, per-entry reason) unless `--device
  <id>` explicitly names that profile (then fail `POLYORCH_DEVICE_UNSUPPORTED_HOST`
  exit 3). Listing is an explicit query that may start vendor daemons/keys, creates no
  run record and writes no workspace files; documented in help/docs/JSON.
- **JSON shapes (pinned; `schemas/query.schema.json` extension + fixtures/goldens):**
  - `device list --json`: `{ "schemaVersion": 1, "command": "device-list",
    "profiles": [{ "id", "provider", "kind", "env", "selectorSummary", "state",
    "stale", "lastQueried": null|string, "identity": null|string, "reason":
    null|string }] }` (identity bounded/escaped; only in explicit JSON query).
  - `device <op> --dry-run --json`: existing plan JSON plus `devicePlan: {
    "profileId", "deviceState": "queried-at-execution", "artifact": { "kind", "verb",
    "ref" }, "appId", "activity": null|string, "steps": ["device-resolve",
    "device-install", "device-launch"] }` (steps reflect operation; no run records).
- **Switching:** `--device <devices-id>` optional override on app commands; effective
  device = `--device` > target `[targets.<id>.device].device` > none; if none, CLI
  fails with a usage/config diagnostic naming `--device`/config default. No persistent
  "current device" file. TUI (P2) selection is target-scoped and session-only: shows
  `(default)` or `(session)`; `Change device` lists only statically compatible declared
  profiles (runtime state shown as status, NOT a selection ban; only artifact/provider/
  host compatibility disables with reason); if no device effective, all three app
  actions (`Run on device`, `Install on device`, `Stop app`) open explicit chooser then
  proceed for the chosen action; selection changes only that target's next invocation
  in the session, resets on restart, never writes config/lock/other targets; switching
  disabled during execution; removed target/profile clears stale session override; a
  live override whose profile becomes statically incompatible after reload is retained
  but disabled with the reason; default changes do not override existing session
  selection; profile env/sdk_root/developer_dir edits take effect next execution;
  env/toolchain session switches do not change device tool resolution (device uses
  profile env/sdk_root/developer_dir; session `--env`/`--toolchain` only affect target
  build prerequisites of `install`/`run`).
- **Hotplug:** no watcher/daemon; every command takes a fresh inventory snapshot. If the
  device goes offline/unauthorized/disconnects before/during execution, fail with the
  state diagnostic; no auto-reconnect/retry. Failed start leaves a booting device
  running; re-run `device start` (idempotent wait) or `device stop`.

### 5. CLI contract, safety tiers, exit codes and events

Command grammar (P1):

```text
polyorch device list [--device <device-id>] [--json]
polyorch device start <device-id>
polyorch device stop <device-id> [--confirm]
polyorch device install <target-id> [--device <device-id>]
polyorch device run <target-id> [--device <device-id>]
polyorch device stop-app <target-id> [--device <device-id>]
```

- `<device-id>`/`<target-id>` are declared ids (or existing `target:<id>` selector
  syntax resolving to a target); any task/artifact/bundle selector or target-verb suffix
  on device app commands fails with usage diagnostic (exit 2). `--device` is optional
  when target binding has a default; absent both fails usage diagnostic (exit 2).
- Global flags: `--device`/`--device-lock-timeout` accepted only for `device`
  subcommands (rejected elsewhere as unknown/usage). `--device-lock-timeout <secs>`
  (0..=3600, default 30) bounds host lease wait; cancellation interrupts waiting.
  `--env`/`--toolchain`: accepted on device `install`/`run` and scoped only to target
  build prerequisites; accepted but no effect on `device list/start/stop/stop-app`/
  `uninstall` (documented and tested); never change device tool resolution.
  `--json` supported; `--dry-run`/plan static previews validate config/binding/kind/env
  and print planned prerequisites/operations with `deviceState:
  "queried-at-execution"`; no tools, builds, run records or workspace writes.
- Run records: mutating/action device commands (`start/stop/install/run/stop-app`,
  P2 uninstall/forward add/remove, P3 create/delete/erase/pair/connect) create
  `.polyorch/runs/<run-id>/` using existing layout: `events.ndjson`, `provenance.json`,
  per-task logs `logs/<safe-task-id>.stdout.log`/`.stderr.log`. `device list` and
  dry-run create no run records and write no workspace files.
- Events contract (extends existing schema via tooling/fixtures/goldens):
  - `taskStarted.kind` enum adds `"device"`; `taskId` remains
    `^[a-z][a-z0-9_-]*$`; device phase task ids are `device-resolve`,
    `device-install`, `device-launch`, `device-stop-app`, `device-start`,
    `device-stop`, `device-erase`; prerequisite target build tasks keep existing ids.
  - `runStarted.planDigest` for device commands = sha256 of deterministic static
    device-plan descriptor (profile id, provider/kind, env, artifact `{kind,verb,ref}`,
    app_id, activity, operation, relevant flags), excluding host observations/secrets;
    `device list` emits no events.
  - Events/NDJSON/human logs carry profile id/provider/kind only (no raw serial/UDID);
    raw identity only in owner-only local `provenance.json` and explicit `--json`
    query/diagnostic fields; `schemas/events.schema.json`, `schemas/query.schema.json`,
    `schemas/provenance.schema.json`, `tests/golden/schema-freeze.json` and fixtures
    updated via tooling in P1-7/P1-8.
- Safety matrix:

| Command | Kind | `--frozen` | Confirmation | Native side effects |
|---|---|---|---|---|
| `device list` | explicit query | rejected | none | may start `adb`/CoreSimulator daemons, read vendor state; no run record/workspace write |
| `device start` | device mutation | rejected | none | starts AVD/simulator detached, waits boot; run record |
| `device stop` | device mutation (destructive) | rejected | `--confirm` (CLI; TUI existing confirm) | stops simulator/emulator; idempotent if already stopped; run record |
| `device install` | app mutation | rejected | none | installs/overwrites declared artifact on device; run record |
| `device run` | app mutation | rejected | none | build prerequisites, install, launch; run record |
| `device stop-app` | app mutation | rejected | none | force-stop/terminate declared `app_id`; run record |
| P2 `device logs` | explicit query/stream | rejected | none | reads native log stream/output; follow stream acquires lease/run record |
| P2 `device uninstall` | destructive app mutation | rejected | `--confirm` / TUI confirm | removes app and data; run record |
| P2 `device forward add/remove` | mutation on device transport | rejected | none | adds/removes adb forward rules; run record |
| P3 `device create` | device object mutation | rejected | none; fail closed on existing name | creates AVD/simulator object; run record |
| P3 `device delete/erase` | destructive device object mutation | rejected | `--confirm` / TUI confirm | deletes synthetic device object / erase flow; run record |
| P3 `device pair/connect` | trust/transport mutation | rejected | native interactive; `--pair-code-stdin` explicit | pairs/connects wireless device; run record |

- CLI destructive confirmation is `--confirm` only (no implicit TTY prompt; missing flag
  fails closed with `POLYORCH_DEVICE_CONFIRMATION_REQUIRED`, exit 2). TUI reuses
  existing confirmation behavior (`Y/Enter` confirm, `N/Esc` cancel); after confirm TUI
  revalidates target/profile/device identity+static compatibility and appends
  `--confirm` to child args; cancellation spawns nothing.
- Diagnostic codes (registered in `schemas/diagnostics.json`, sample fixtures, generated
  registry docs/coverage; `scripts/ci/check-diagnostics.py` extended with `DEVICE` area)
  and exit-code table aligned with existing `cli.md` matrix:

| Exit | Codes |
|---|---|
| 0 | success (idempotent no-op start/stop included) |
| 1 | runtime/task failure/timeout/cancellation/internal: `POLYORCH_DEVICE_OPERATION_FAILED`, `POLYORCH_DEVICE_DISCONNECTED`, `POLYORCH_DEVICE_BOOT_TIMEOUT`, `POLYORCH_DEVICE_LOCKED` (lease wait timeout/contention after wait), `POLYORCH_DEVICE_ERASE_PARTIAL` |
| 2 | usage/config/schema/frozen/tool-missing/platform-prerequisite unmet (existing matrix): config/validation errors (including missing/unknown env binding — no separate runtime ENV_REQUIRED code), `POLYORCH_DEVICE_CONFIRMATION_REQUIRED`, `POLYORCH_DEVICE_FROZEN_UNSUPPORTED`, `POLYORCH_DEVICE_UNSUPPORTED_SELECTOR`, `POLYORCH_DEVICE_TOOL_MISSING`, `POLYORCH_DEVICE_ARTIFACT_NOT_FOUND`, `POLYORCH_DEVICE_ARTIFACT_AMBIGUOUS`, `POLYORCH_DEVICE_ARTIFACT_MISMATCH`, `POLYORCH_DEVICE_NOT_FOUND`, `POLYORCH_DEVICE_AMBIGUOUS`, `POLYORCH_DEVICE_NOT_READY`, `POLYORCH_DEVICE_UNAUTHORIZED`, `POLYORCH_DEVICE_OFFLINE`, `POLYORCH_DEVICE_UNPAIRED`, `POLYORCH_DEVICE_SIGNING_REQUIRED`, `POLYORCH_DEVICE_ALREADY_EXISTS`, `POLYORCH_DEVICE_DEVICE_RUNNING`, `POLYORCH_DEVICE_APP_NOT_RUNNING`, `POLYORCH_DEVICE_FORWARD_CONFLICT`, `POLYORCH_DEVICE_ADDRESS_REQUIRED`, `POLYORCH_DEVICE_PAIR_TTY_REQUIRED` |
| 3 | valid canonical platform/target unsupported by current PolyOrch capability with no task executed: `POLYORCH_DEVICE_UNSUPPORTED_HOST`, `POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY` |

  Every new P2/P3 code is registered in the table above before implementation; tests
  assert representative code→exit pairs.

### 6. Platform provider contracts and capability matrix

All tool invocations use the active profile's env binding (clean PATH/HOME/TMPDIR from
the selected EnvProvider) plus optional `sdk_root` (`ANDROID_HOME`/`ANDROID_SDK_ROOT`)
or `developer_dir` (`DEVELOPER_DIR`) injected only into the device child env; no
ambient host PATH/ANDROID_HOME/DEVELOPER_DIR lookup. Missing binding/tool yields
config validation error (exit 2) / `POLYORCH_DEVICE_TOOL_MISSING` (exit 2). Clean HOME
note: `~/.android/avd` and `~/.android/adbkey` resolve under that env's HOME; the env
binding is responsible for providing a usable HOME/AVD location (documented; mock
fixtures assert child env). Providers parse structured JSON only where documented
(`simctl --json`, `devicectl --json-output <private-temp-file>`); all other native
output uses documented bounded line grammars with version-tagged fixtures, field-length
caps (serial/udid/model 256, names 512, line 8 KiB, max 4096 lines), overflow
fail-closed (`POLYORCH_DEVICE_OPERATION_FAILED`, never truncate inventory/status),
control-character escaping/sanitization and D98 redaction (registered literal secrets
only) applied to all captured stdout/stderr/diagnostics/provenance in P1+; unknown/
malformed output falls back to `POLYORCH_DEVICE_OPERATION_FAILED`. Auth/signing
classification uses exit status plus bounded provider pattern table; no raw prose is
echoed unescaped.

**Android provider (official Android SDK tools):**

| Operation | Support | Exact native contract (fake-tool fixtures pin argv/parse/env) |
|---|---|---|
| list/status | emulator + physical | `adb devices -l` (documented line grammar; states map to normalized set; `model` comparison normalizes spaces to `_` case-sensitively); `emulator -list-avds` for declared AVDs; running emulator -> AVD via `adb -s <serial> emu avd name`; match `api_level` via `adb -s <serial> shell getprop ro.build.version.sdk` (online ready devices only; unknown value => no match / bounded diagnostic); unauthorized/offline skip extra query |
| start | emulator only | spawn `emulator -avd <name> <allowlisted boot_args...>` detached (new session/process group, stdin null, no PDEATHSIG/reaping, stdout/stderr raw log file); poll `adb devices -l` + `adb -s <serial> emu avd name` until mapped online, then `adb -s <serial> shell getprop sys.boot_completed` == `1` within `timeout_secs`; physical returns unsupported_capability (exit 3) |
| stop | emulator only | exact `adb -s <serial> emu kill`; physical returns unsupported_capability; already stopped identifiable AVD is no-op success |
| install | emulator + physical | `adb -s <serial> install -r <apk>`; single APK only P1 |
| run | emulator + physical | prerequisite build -> install -> launch: if `activity` set compose component per §2 (relative `.X` -> `<app_id>/.X`, full `<app_id>/<component>` validated), run `adb -s <serial> shell am start -W -S -n <component>` (force-stop existing instance for deterministic relaunch); if omitted run `adb -s <serial> shell cmd package resolve-activity --brief <app_id>` (documented multi-line output including `priority=...`; parse bounded component grammar; exactly one component required, none/multiple fail) then `am start -W -S -n <component>`; fixed argv tokens, no shell |
| stop-app | emulator + physical | `adb -s <serial> shell am force-stop <app_id>` |
| P2 logs | emulator + physical | one-shot `adb -s <serial> logcat -d -t <lines>` (default 200, 1..=10000); `--app` uses `adb -s <serial> shell pidof <app_id>` then `logcat --pid=<pid>` (not running -> `POLYORCH_DEVICE_APP_NOT_RUNNING` exit 2); `--follow` streams `adb -s <serial> logcat -v threadtime [--pid=<pid>]` through D98 framing/redaction/cancel (registered-literal redaction only) |
| P3 create/delete | emulator only | create `avdmanager create avd -n <avd> -k <system_image> -d <device>` with stdin hardware-prompt answer pinned/fixture; delete `avdmanager delete avd -n <avd>` (stopped-only, `--confirm`); create requires installed `system_image`, missing -> hint diagnostic; existing object -> `POLYORCH_DEVICE_ALREADY_EXISTS` |
| P3 erase | emulator only | Ruling 22 boot-wipe-stop: stopped-only + `--confirm` + lease; spawn detached fixed `emulator -avd <avd> -wipe-data -no-window` (no user boot_args), map/wait `sys.boot_completed=1` within timeout, then `adb -s <serial> emu kill`; confirm stopped before success; timeout/cancel best-effort kill and `POLYORCH_DEVICE_ERASE_PARTIAL`/honest diagnostic; no AVD file edits, no downloads |
| P3 pair/connect | physical wireless | profile `address` required at command (`POLYORCH_DEVICE_ADDRESS_REQUIRED` if absent); pair/connect use profile/address lease without inventory pre-resolution; default TTY interactive `adb pair <address>` (PolyOrch never reads code; non-TTY -> `POLYORCH_DEVICE_PAIR_TTY_REQUIRED` exit 2); explicit `--pair-code-stdin` reads bounded `^[0-9]{6}$` code from stdin, passes only native child argv `adb pair <address> <code>` (same-user visibility disclosed; never in PolyOrch argv/env/config/log/provenance/lock/screen); `adb connect <address>` then verify online via inventory; TUI disables pairing (CLI-only) |

**Apple provider (official Xcode tools; macOS host required):**

| Operation | Support | Exact native contract |
|---|---|---|
| list/status | simulator + physical | `xcrun simctl list devices --json`; `xcrun devicectl list devices --json-output <private-temp>` (temp file in owner-only dir via O_EXCL/0600; RAII cleanup normal/error + best-effort SIGTERM/SIGINT handler after terminating/waiting child; SIGKILL residual documented bounded/owner-only; parse JSON only, never terminal text; overflow/malformed fail closed) |
| start | simulator only | `xcrun simctl boot <udid>` (headless; does not open Simulator.app — documented) then `xcrun simctl bootstatus <udid> -b` within timeout; already booted = idempotent wait/no-op; physical returns unsupported_capability (exit 3) |
| stop | simulator only | `xcrun simctl shutdown <udid>`; already shutdown = no-op success; physical returns unsupported_capability (exit 3) |
| install | simulator + physical | simulator `xcrun simctl install <udid> <path.app>`; physical `xcrun devicectl device install app --device <id> <path.app>`; signing/provisioning failure maps to `POLYORCH_DEVICE_SIGNING_REQUIRED` (exit 2); app bundle signed by Xcode/Gradle, PolyOrch never signs |
| run | simulator + physical | simulator: install then `xcrun simctl launch --terminate-running-process <udid> <bundle_id>` (relaunch stops prior instance); physical: install then `xcrun devicectl device process launch --device <id> --terminate-existing <bundle_id>` where capability matrix marks supported (exact options pinned by version table/fake fixture; otherwise unsupported capability exit 3) |
| stop-app | simulator + physical capability-gated | simulator `xcrun simctl terminate <udid> <bundle_id>`; physical default unsupported in P1 unless recorded tool-version capability matrix validates a compliant native terminate command (exact argv pinned in fixture/optional macOS lane); otherwise `POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY` (exit 3) |
| P2 logs | simulator; physical default unsupported | simulator via capability matrix `xcrun simctl spawn <udid> log show` (one-shot) / `log stream` (follow) with bounded predicate for app process if supported; unsupported variations return capability diagnostic (exit 3); no third-party syslog helper |
| P2 uninstall | simulator; physical capability-gated | simulator `xcrun simctl uninstall <udid> <bundle_id>`; physical only if official tool version capability matrix records a native uninstall command, else unsupported (exit 3); `--confirm` required |
| P3 create/delete/erase | simulator | create `xcrun simctl create <name> <device_type> <runtime>`; erase `xcrun simctl erase <udid>` (stopped-only, `--confirm`); delete `xcrun simctl delete <udid>` (stopped-only, `--confirm`); runtime must already be installed; existing object -> `POLYORCH_DEVICE_ALREADY_EXISTS` |
| P3 pair/connect | physical | `device pair` runs `xcrun devicectl manage pair` interactively (TTY required; no device/address arg; device-side confirmation; no code captured) then verifies expected profile by inventory; `device connect` for iOS returns unsupported_capability (exit 3; pairing + inventory is the Apple flow); `address` forbidden on iOS profiles; TUI disables pairing (CLI-only) |

Shared rules: iOS provider rejects execution on non-macOS hosts with
`POLYORCH_DEVICE_UNSUPPORTED_HOST` (exit 3); host-platform check uses provider-context
host observation with test override seam; Android physical start/stop and iOS physical
start/stop are unsupported capability; artifacts kind must match provider
(`apk`→Android, `app`→iOS) before tool invocation; all provider calls execute with
profile env (+ optional injected sdk_root/developer_dir) and no shell.

### 7. Locking and detached lifecycle details

- **No scheduler change (Ruling 21):** device operations execute inline after build
  prerequisites; `ScheduledNode`/`conflict_reason` remain unchanged. Concurrency:
  - Host-wide advisory lease per resolved device identity: deterministic per-UID
    directory independent of caller env (`$XDG_RUNTIME_DIR` only if owned by current
    uid, mode 0700, same filesystem and real path valid; else
    `/tmp/polyorch-device-locks-<uid>`); create/check directory with owner/mode checks
    (`lstat`/`fstat` uid == geteuid, mode 0700, no symlink, not world-writable); lock
    file name = lowercase hex `sha256("polyorch-device:" + canonical identity)` under fd
    opened directory; `O_NOFOLLOW|O_CLOEXEC|O_CREAT`, 0600, owner-checked; flock
    exclusive; **never unlink lock files**; release on drop; crash auto-releases flock;
    in-process mutex/set prevents same-process overlapping acquisitions on the same
    hashed key.
  - Default wait 30 s (`--device-lock-timeout` 0..=3600; cancellable); contention after
    wait -> `POLYORCH_DEVICE_LOCKED` exit 1. Lock files contain no secrets/state. All
    device mutations and P2 logs-follow/forward mutations acquire the lease; `device
    list`/static dry-run do not. P3 create/delete/erase acquire device/profile/AVD
    identity lease; pair/connect lease keyed by profile/address identity; Android erase
    holds lease through boot-wipe-stop.
- **Detached spawn:** `device start` and Android erase use explicit detached spawn: new
  session/process group, stdin null, **no `PR_SET_PDEATHSIG`**, excluded from subreaper
  reaping and process-tree termination; stdout/stderr redirected to append-only raw log
  `.polyorch/runs/<run-id>/logs/device-detached.raw.log` created
  `O_CREAT|O_NOFOLLOW|O_CLOEXEC|O_APPEND` mode 0600; explicitly exempt from D98
  redaction/bounding (raw native console output, no active size cap; manual run-dir
  cleanup; documented). Cancel/timeout kills only waiting poll helpers; detached device
  survives PolyOrch exit and log remains writable; stop resolves by declared identity/
  serial/UDID, never PID.
- **Wait/cancel:** provider-native blocking/polling bounded by `timeout_secs` (default
  300 s); timeout -> `POLYORCH_DEVICE_BOOT_TIMEOUT` (exit 1), device left running;
  cancellation stops waiting, releases lease, reports state truthfully; already-stopped
  emulator/simulator stop is no-op success; missing/ambiguous fail normally.
- **Provenance/local state:** mutating device commands write run records with
  `provenance.json` recording operation, profile id, provider, kind, resolved identity
  (raw serial/UDID local-only owner-only file), env, state transitions, artifact ref/
  kind/digest, outcome; events/NDJSON/human logs only carry profile id/provider/kind
  (no raw serial/UDID); config/lock never contain identity; captured logs/diagnostics
  bounded/escaped and D98-redacted (registered literal secrets only) in P1+; detached
  raw log exempt per above.

### 8. P2/P3 detailed contracts

- **P2 logs:** `polyorch device logs <target-id> [--device <device-id>] [--follow]
  [--lines <1..=10000>] [--json]`; `<target-id>` resolves binding app_id; default
  one-shot snapshot (200 lines), `--follow` streams with cancellation/D98
  framing/redaction (registered literals only)/lease/run record; `--json` emits NDJSON
  events (device kind task ids, bounded/escaped, profile id only); platform capability
  matrix above; rejected under `--frozen`, zero tool call in dry-run.
- **P2 uninstall:** `polyorch device uninstall <target-id> [--device <device-id>]
  --confirm`; resolves app_id from binding; capability-gated; requires `--confirm`
  (CLI) / TUI existing confirm (`Y/Enter`, then TUI revalidates and appends
  `--confirm`); removes app + data; diagnostics per exit table; run record; no secrets.
- **P2 forward:** `polyorch device forward add <device-id> --local <port> --remote
  <port>`, `remove <device-id> --local <port>`, `list <device-id> [--json]`; Android
  only; exact `adb -s <serial> forward --list` (parse lines `<serial> tcp:<local>
  tcp:<remote>`, filter exact device serial), `forward tcp:<local> tcp:<remote>`,
  `--remove tcp:<local>`; ports 1..=65535; add idempotent for identical mapping,
  conflicting local port -> `POLYORCH_DEVICE_FORWARD_CONFLICT` exit 2; no automatic
  cleanup; iOS unsupported capability exit 3; add/remove acquire lease + run record,
  list no lease/run record.
- **P2 TUI:** existing layout extended (see §9 mockup); Devices section; target Details
  additive device block (`device` line, `Change device`, `Run on device`, `Install on
  device`, `Stop app`), all existing target actions/keys preserved (`Configure C`,
  `Build b`, `Test t`, `Pack p`, `Run r`, `Clean c`, `Install i`, `Deploy D`); device
  actions reachable via Details focus/Enter/Palette, no conflicting global letters;
  chooser compatibility static only (disabled reason: artifact mismatch/unsupported
  host), runtime state shown as status (never selection ban); state rules:
  - binding absent -> all app device actions disabled `(disabled: no device binding)`;
  - binding present, no effective device -> Details `device: (not selected)`; all three
    app actions open explicit chooser then proceed;
  - effective default invalid/incompatible/unsupported host -> disabled with reason;
  - runtime states/freshness never disable (execution re-resolves and returns state
    diagnostic or idempotent start/stop); physical start/stop disabled
    `(disabled: unsupported capability)`; `--frozen` disables all device actions
    `(disabled: frozen)` with zero tool calls; active execution disables all device
    actions except `[Cancel x]`.
  - Refresh contract covers all refresh paths: F5, Ctrl-R, palette `view.refresh`
    when focus is in Devices section/device chooser trigger explicit device inventory
    query; outside device context they refresh workspace only and never query devices;
    TUI startup never queries devices.
  - Session override lifecycle §4 (profile edit incompatible retained-disabled, removed
    clears override, target switch isolated, default change does not override, env/
    toolchain session switches only affect target build prerequisites, not device tool
    resolution).
  - TUI `device pair` is disabled with `(disabled: requires interactive terminal; use
    CLI)` (no palette interactive prompt, no code input field; CLI-only).
  - Confirmation parity: existing prompt-line `Y/Enter` confirm / `N/Esc` cancel;
    after confirm TUI revalidates target/profile/device identity/static compatibility
    before spawning and appends `--confirm`; if revalidation fails, spawn nothing and
    show error; worker revalidates after lease/state.
  - `--plain`/line mode hides Devices section (device commands remain available via
    CLI; documented and tested).
  - TUI exec integration: `TuiExecRequest` gains resolved device id; `device
    run/install/stop-app --json` NDJSON event contract per §5 (task ids
    `device-resolve`/`device-install`/`device-launch`/`device-stop-app`, kind
    `device`); TUI forwards session `--env`/`--toolchain` only for target build
    prerequisites, unchanged for device tool resolution; TUI parses events, renders
    task/log/cancel, tests mouse parity, `?` help, palette ordering/disabled
    annotations, compact/narrow rendering, `--plain` behavior, loading/error/empty
    states, exact status/footer strings (`device:<id> (session|default)`).
- **P3 provisioning:** P3 adds closed schema keys `provision` and `address` per §2;
  `device create <device-id> [--json]` wraps native create with already-installed
  image/runtime (no download; missing -> hint); fail closed
  `POLYORCH_DEVICE_ALREADY_EXISTS` exit 2 on existing object; `device erase/delete
  <device-id> --confirm` require stopped state (`POLYORCH_DEVICE_DEVICE_RUNNING` exit
  2 if running) + confirm; Android erase boot-wipe-stop contract per §6/Ruling 22;
  iOS erase `simctl erase`; confirm-before-lock then post-lock identity/state
  revalidation (TOCTOU tests); exact argv per §6; diagnostics/events/schema/docs tests;
  fixed argv/lease; no AVD/SDK file edits/downloads.
- **P3 pair/connect and doctor:** `device pair <device-id>`:
  Android requires profile `address` (`POLYORCH_DEVICE_ADDRESS_REQUIRED` exit 2 if
  absent), uses profile/address lease without pre-pair inventory resolution; default
  TTY native interactive `adb pair <address>` (non-TTY -> `POLYORCH_DEVICE_PAIR_TTY_REQUIRED`
  exit 2), PolyOrch never captures code (TUI disabled/CLI-only); explicit
  `--pair-code-stdin` (CLI non-TTY allowed) reads `^[0-9]{6}$` bounded from stdin and
  passes only native child argv `adb pair <address> <code>` with same-user visibility
  disclosed; after pairing verify via inventory. iOS pair runs interactive
  `xcrun devicectl manage pair` (no address; TTY; device-side confirmation) then
  verifies expected profile via inventory; `device connect` Android only (`adb connect
  <address>` + verify online), iOS returns unsupported_capability (exit 3);
  `address` forbidden on iOS profiles. `doctor --devices` is P3 explicit opt-in
  (tool/env/host/profile/artifact kind/signing readiness checks when native tools
  permit; no credentials; rejected under `--frozen`/`--dry-run`); plain `doctor` never
  invokes device tools (fake-tool purity test).

### 9. Planned TUI mockup (P2; Adjudication 16; illustrative, keys not frozen)

P1 stays CLI/JSON/describe/plan only (Adjudication 12). P2 adds device entries to the
existing full-screen TUI layout (Workspace/Files sidebar, Main Details, Logs below
Main), reusing existing footer/action-bar/palette/confirmation patterns. Shortcut
letters/buttons are illustrative; the plan pins behavior, not labels. Device inventory
is queried only by explicit device refresh (F5/Ctrl-R/view.refresh in Devices
context/chooser); outside device context global refresh never starts vendor daemons.

#### 9.1 App target selected: device switch and build/install/launch flow

Selecting an app target keeps **all** existing target actions and adds a target-scoped
Device block. New device actions are separately labeled (`Run on device`, `Install on
device`, `Stop app`, `Change device`) and reachable via Details focus/Enter or palette;
existing `r` (Run), `i` (Install), `D` (Deploy), `d` (env reset in other contexts), `x`
keep their meanings.

```text
 Workspace Outline                  │ Main: Details
 ▾ Targets (2)                      │ target: android_app   kind: gradle
   ▸ android_app [gradle]           │ adapter: gradle      env: default (default)
   ▸ ios_app [swiftpm]              │ needs: -             used by: -
 ▾ Tasks (1)                        │ Device
 ▾ Devices (3)                      │   device    pixel_avd (session)
   ● pixel_avd                      │   app_id    com.example.app
     android/emulator  ready        │   artifact  apk: artifact:android_app/app-debug.apk
   ○ iphone_sim                     │   activity  .MainActivity
     ios/simulator     stopped      │   provider  android / emulator
   ◌ lab_iphone                     │   env       system (default)
     ios/physical      unauthorized │   sdk_root  /opt/android-sdk
 ▾ Environments (1)                 │
   • default [active]               │ [Configure C] [Build b] [Test t] [Pack p]
                                    │ [Run r] [Clean c] [Install i] [Deploy D]
                                    │ [Run on device] [Install on device] [Stop app]
                                    │ [Change device]
 ├──────────────────────────────────┼──────────────────────────────────────────────────┤
 │ Files (F)                        │ Logs  [Clear l] [Follow f] [Wrap w] [Top g] [Bottom G]
 │   polyorch.toml                  │ 14:02:11 INFO device: inventory refreshed
 │   examples/...                   │ 14:02:34 INFO device: lease acquired pixel_avd
 │                                  │ 14:02:35 INFO device: target build complete
 │                                  │ 14:02:37 INFO device: installing apk (0.8s)
 │                                  │ 14:02:39 INFO device: launched com.example.app
 ├──────────────────────────────────┴──────────────────────────────────────────────────┤
 │ ready focus:Workspace  edit:off  all:off  zoom:none  | device:pixel_avd (session) │
 │ Run on device  Change device  Actions Ctrl-P  Tab focus  ? help  q quit            │
```

Target/device switching and state rules:

- Binding absent: device actions disabled `(disabled: no device binding)`; Details
  `device: -`.
- Binding present, no default/session device: `device: (not selected)`; all three app
  actions open explicit chooser then proceed; no auto-selection.
- Default invalid/incompatible/unsupported host: disabled `(disabled: <reason>)`;
  `Change device` still accessible.
- `Change device` chooser lists declared profiles: compatible static profiles
  selectable regardless of runtime state; incompatible visible disabled `(disabled:
  artifact mismatch)` / `(disabled: unsupported host)`. Opening/refreshing chooser is
  explicit query (documented vendor-daemon side effect).
- Selecting updates only that target's next invocation (`(session)`), never writes
  `polyorch.toml`/lockfile/other targets; target switch preserves each target's own
  override; removed target/profile clears override; profile reload becoming
  incompatible retains override but disabled; default change never overrides live
  session selection; switching/other device actions disabled during execution with
  `[Cancel x]` available.

```text
 Select device for android_app ───────────────────────────────────────────────────────
 ● pixel_avd     android/emulator  ready                    (selected)
 ○ iphone_sim    ios/simulator     stopped                  (disabled: artifact mismatch)
 ◌ lab_phone     android/physical  unauthorized             (selectable; state shown)
 [Cancel Esc]   [Select Enter]   [Refresh devices]
```

#### 9.2 Device selected directly in Workspace

Selecting a row under `Devices (N)` shows device-level Details and capability-gated
actions; runtime states render from last explicit refresh (`unknown`/stale until
refreshed).

```text
 Workspace Outline                  │ Main: Details
 ▾ Targets (2)                      │ device: pixel_avd
   ▸ android_app [gradle]           │ provider   android / emulator
   ▸ ios_app [swiftpm]              │ selector   avd=Pixel_8_API_35
 ▾ Devices (3)                      │ env        system (default)
   ● pixel_avd                      │ sdk_root   /opt/android-sdk
     android/emulator  ready        │ state      ready  (queried 14:02:11, fresh)
   ○ iphone_sim                     │ lease      free
     ios/simulator     stopped      │ apps       android_app: com.example.app
   ◌ lab_iphone                     │
     ios/physical      unauthorized │ [Start] [Stop] [Run android_app] [Stop app]
 ├──────────────────────────────────┼──────────────────────────────────────────────────┤
 │ Files (F)                        │ Logs  [Clear l] [Follow f] [Wrap w] [Top g] [Bottom G]
 │   polyorch.toml                  │ 14:02:11 INFO device: inventory refreshed
 │   examples/...                   │ 14:02:34 INFO device: lease acquired pixel_avd
 ├──────────────────────────────────┴──────────────────────────────────────────────────┤
 │ ready focus:Workspace  edit:off  all:off  zoom:none  | Start  Stop  Actions Ctrl-P │
```

Legend: `●` ready, `○` stopped, `◐` booting, `◌` unavailable (offline/unauthorized/
unpaired); `unknown` (not yet queried) renders as `?`/stale.

Destructive confirmation uses existing TUI confirmation behavior (prompt-line,
`Y/Enter` confirm, `N/Esc` cancel; after confirm TUI revalidates then appends
`--confirm` to child args):

```text
 Confirm device stop: stop emulator "pixel_avd"? Running apps will be stopped; app data is not deleted. [Y/Enter] Confirm  [N/Esc] Cancel
```

Action Palette (context-aware entries; `(disabled: <reason>)` annotations shown;
pairing code is never a palette/input field; pairing entry disabled in TUI):

```text
Action Palette
> Run on device: android_app › pixel_avd (session)
  Change device: android_app › pixel_avd ...
  Run on device (disabled: no device binding)
  device stop pixel_avd                                   (confirm)
  device install on device: android_app › pixel_avd
  device stop-app: android_app › pixel_avd
  device logs: android_app › pixel_avd --follow           (P2)
  device forward add pixel_avd --local 8080 --remote 8080 (P2)
  device uninstall: android_app › pixel_avd               (P2, confirm)
  device refresh pixel_avd
  device erase iphone_sim                                 (P3, confirm)
  device delete iphone_sim                                (P3, confirm)
  device pair lab_phone                                   (disabled: requires interactive terminal; use CLI)
```

P2 log-follow view uses existing Logs pane framing/redaction/cancel behavior; target-
scoped session switch appears in status (`device:pixel_avd (session)`) and never writes
`polyorch.toml`. During execution other device actions disabled and `[Cancel x]`
available. Under `--frozen`, device rows/actions disabled `(disabled: frozen)` and zero
tool calls; refresh is a no-op with status message. `--plain` hides Devices.

---

## Implementation Tasks

### Phase P1 — Core device face and Android/iOS providers

#### Task P1-1: Config tables, env binding, SDK paths and validation
**Files:** Modify `crates/polyorch-config/src/lib.rs`; create
`crates/polyorch-config/tests/device_config.rs`; update `schemas/polyorch.schema.json`;
add negative fixtures under `tests/negative/config/` and update expected JSON; add
schema fixtures under `tests/fixtures/schema/`.
**Interfaces:** Parsed `DeviceProfile` (`provider`, `kind`, `selector`, `env`,
`boot_args`, `timeout_secs`, `requires_host`, optional `sdk_root`, optional
`developer_dir`; P3 adds `address`/`provision`) and `TargetDeviceBinding` (`device`,
artifact `{kind, verb, ref}`, `app_id`, `activity`) on `Config`; validation uses existing
config diagnostics (missing/unknown env is config error; no runtime ENV_REQUIRED code).
- [x] Step 1: Failing tests `device_config_valid_tables`,
  `device_config_requires_env_binding`, `device_config_unknown_env_fails`,
  `device_config_rejects_unknown_keys`, `device_config_provider_kind_matrix`,
  `device_config_selector_grammars` (avd/serial/udid/match/model/runtime/os_version
  valid + leading-dash/slash/control/invalid UUID rejected),
  `device_config_sdk_developer_paths` (Android/iOS-only, absolute, no `..`/control,
  provider mismatch), `device_config_binding_artifact_table`,
  `device_config_binding_device_ref_must_exist`, `device_config_ios_rejects_activity`,
  `device_config_activity_forms` (relative `.X`, `<app_id>/<X>`, cross-package
  rejected, bare class rejected), `device_config_boot_args_allowlist`,
  `device_config_timeout_bounds`; negative fixtures cover every rule; assert P1 schema
  rejects P3 `address`/`provision`.
- [x] Step 2: Run config tests and verify they fail.
- [x] Step 3: Implement closed parsing/validation and schema updates; reuse existing
  id/selector/path/env binding helpers.
- [x] Step 4: Run `cargo test -p polyorch-config --locked` and schema validation
  scripts; verify negative fixtures match expected diagnostics.

#### Task P1-2: Artifact model mapping, directory bundle support and resolution
**Files:** Modify `crates/polyorch-core/src/` artifact types,
`crates/polyorch-adapters/src/language.rs` (and other adapters as needed),
`crates/polyorch-cli/src/run.rs` (`output_artifacts` classification/collection); create
`crates/polyorch-core/tests/device_artifacts.rs`; fixtures under
`tests/fixtures/device/artifacts/`.
**Interfaces:** Binding kind mapping `apk`→`android-apk`, `app`→`ios-app`; artifact
records expose stable `ref` (`artifact:<target>/<id>` supporting path-shaped ids), kind,
locator (file or `.app` directory bundle), core-computed digest; `.app` bundle bounds
depth <=8, entries <=4096, bytes <=4 GiB, reject escaping symlinks/special files;
`resolve_device_artifact(target, verb, run_records, ref, kind) -> Result<ResolvedArtifact,
Diagnostic>`; existing non-bundle file artifact behavior/goldens unchanged.
- [ ] Step 1: Failing tests `apk_kind_mapping_android_apk`,
  `app_bundle_classified_ios_app`, `app_bundle_rejects_symlink_escape_and_special`,
  `app_bundle_depth_entries_bytes_bounds`, `artifact_path_shaped_ref_resolution`,
  `artifact_ref_not_found`, `artifact_ref_ambiguous`, `artifact_kind_mismatch`,
  `artifact_verb_prerequisite_failure_stops_before_device`,
  `existing_file_artifact_kinds_unchanged`, stable fixture ids for gradle/xcode
  producers.
- [ ] Step 2: Verify red.
- [ ] Step 3: Implement collection/resolution/digest/classification; keep existing
  tests/goldens green.
- [ ] Step 4: Run core/adapters/cli tests and schema/golden checks touching artifacts.

#### Task P1-3: Core device model, resolution, state, diagnostics and host seam
**Files:** Create `crates/polyorch-core/src/device.rs`; create
`crates/polyorch-core/tests/device_model.rs`; modify `crates/polyorch-core/src/lib.rs`;
update `schemas/diagnostics.json`, `tests/fixtures/diagnostics/sample-objects.json`,
`tests/golden/diagnostic-coverage.json` via tooling (and `scripts/ci/check-diagnostics.py`
in P1-8 for DEVICE area).
**Interfaces:** `DeviceProviderId`, `DeviceKind`, `DeviceProfile`, `DeviceSelector`,
`DeviceInventoryItem`, `DeviceIdentity`, `DeviceState` (all §4 states + freshness),
`DeviceCapability`, `ProviderContext` (clean env/PATH from profile env, optional
sdk_root/developer_dir injection, workspace root, host-platform observation/override
seam, timeout/cancel, fake-tool resolver), operation preconditions/diagnostics
(`NOT_READY`, etc.), resolution result, artifact binding resolution hook; provider
trait never writes config/lock.
- [ ] Step 1: Failing tests for exact/unique/ambiguous selection, all state mappings
  (stopped vs missing AVD `not_found`, unknown/freshness, unsupported host), operation
  preconditions/exit mapping per §5, capability matrix, host-platform seam, diagnostics
  fixtures for all codes.
- [ ] Step 2: Verify red.
- [ ] Step 3: Implement model/resolution/state; register diagnostics via tooling.
- [ ] Step 4: Run core tests and diagnostics/schema-golden scripts.

#### Task P1-4: Per-device host lease and detached spawn seam (no scheduler change)
**Files:** Create `crates/polyorch-core/src/device_lock.rs`; modify
`crates/polyorch-core/src/scheduler.rs` only for detached spawn helper (add bypass of
PDEATHSIG/subreaper/process-tree ownership); tests in `device_lock.rs` and
`crates/polyorch-core/tests/device_spawn.rs`.
**Interfaces:** `DeviceLease`; `acquire_device_lease(paths, canonical_identity, timeout,
cancel)` with per-UID directory validation, owner/mode/symlink checks, hashed filename
`sha256("polyorch-device:" + identity)` hex, `O_NOFOLLOW|O_CLOEXEC|O_CREAT` 0600, never
unlink, flock/crash release, in-process map; detached spawn helper: new session/process
group, stdin null, no `PR_SET_PDEATHSIG`, no reaping, stdout/stderr redirected to raw
append log file (`O_CREAT|O_NOFOLLOW|O_CLOEXEC|O_APPEND` 0600). No `ScheduledNode`/
`conflict_reason` changes.
- [x] Step 1: Failing tests `lease_same_identity_serializes_processes`,
  `lease_distinct_identities_do_not_conflict`,
  `lease_identity_hash_filename_rejects_traversal` (identity containing `/`, `..`,
  spaces, long serial 256 chars, no path escape/NAME_MAX failure),
  `lease_never_unlinks_lock_file`, `lease_releases_on_drop_and_crash`,
  `lock_dir_rejects_symlink_foreign_owner_or_mode`,
  `lock_wait_timeout_and_cancel`, `detached_spawn_has_no_pdeathsig_and_survives_parent`
  (assert child env/parent exit), `detached_raw_log_mode_symlink_and_writable_after_
  parent_exit`.
- [x] Step 2: Verify red.
- [x] Step 3: Implement lease/spawn helper; keep existing scheduler/parallel tests
  unchanged and green.
- [x] Step 4: Run core tests including existing parallel/scheduler suites.

#### Task P1-5: Android provider (official adb/emulator, env-bound)
**Files:** Create `crates/polyorch-adapters/src/device/mod.rs`,
`crates/polyorch-adapters/src/device/android.rs`; modify
`crates/polyorch-adapters/src/lib.rs`; create
`crates/polyorch-adapters/tests/device_providers_android.rs`; fixtures under
`tests/fixtures/device/tools/android/`.
**Interfaces:** Implements `DeviceProvider` for `android` with §6 exact argv/parsing:
list/status (bounded `adb devices -l` grammar/model normalization, `emulator
-list-avds` AVD present/absent mapping, `adb -s <serial> emu avd name`,
`getprop ro.build.version.sdk` match), detached start (allowlisted boot_args, env +
sdk_root injection, readiness poll), stop (`emu kill`), install, run (`am start -W -S`
with activity composition + default-entry resolve multi-line parse, unique component),
stop-app; tools from profile env only; output caps fail-closed, sanitization + D98
redaction sentinel; auth/signing error table; no shell.
- [ ] Step 1: Failing fake-tool tests for list states/model normalization/API match
  (unknown/offline), AVD mapping stopped vs not_found, start argv/allowlist/sdk_root
  env injection/wait/timeout/idempotent, stop, install, run explicit+relative+default
  entry (zero/ambiguous/multiline fixture), relaunch flag, stop-app, missing tool/env,
  output sanitization/redaction/overflow payloads, malformed output fallback, physical
  unsupported start/stop, unauthorized/offline/not_ready before mutation, exit codes.
- [ ] Step 2: Verify red.
- [ ] Step 3: Implement provider; assert fake argv records/env and no shell.
- [ ] Step 4: Run Android provider tests + full adapters suite.

#### Task P1-6: Apple provider (simctl/devicectl, env-bound, macOS-only)
**Files:** Create `crates/polyorch-adapters/src/device/ios.rs`; create
`crates/polyorch-adapters/tests/device_providers_ios.rs`; fixtures under
`tests/fixtures/device/tools/apple/`.
**Interfaces:** Implements `DeviceProvider` for `ios` with §6 exact contracts:
non-macOS host guard via provider context; env + developer_dir injection; simulator
JSON list, runtime normalization, boot+bootstatus -b, shutdown, install, launch
`--terminate-running-process`, terminate; physical JSON list via private temp
`--json-output` (RAII cleanup + best-effort signal cleanup after child wait; SIGKILL
residual documented; JSON only), install, launch `--terminate-existing` capability
matrix, physical stop-app default unsupported unless version-table support; signing
error classification; capability matrix version tags; headless documented; output
caps fail-closed, sanitization/redaction sentinel.
- [ ] Step 1: Failing fake-`xcrun` tests: simulator list/boot/bootstatus timeout/
  shutdown/install/launch/terminate; physical JSON parse/state mapping/install/launch;
  runtime normalization; signing-required; non-macOS host; missing env/tool;
  malformed/oversized JSON fail closed; temp-file safety/symlink/mode/cleanup/residual;
  developer_dir env injection; unsupported physical start/stop; physical stop-app
  default unsupported + version-table supported fixture; sanitization/redaction
  sentinel payloads; exit codes.
- [ ] Step 2: Verify red.
- [ ] Step 3: Implement provider/capability matrix/temp handling.
- [ ] Step 4: Run Apple provider tests + full adapters suite.

#### Task P1-7: CLI device flow, safety tiers, events, provenance and exit codes
**Files:** Create `crates/polyorch-cli/src/device.rs`; modify
`crates/polyorch-cli/src/main.rs` (parse/dispatch/usage/global flags/exit mapping),
`crates/polyorch-cli/src/run.rs` (prerequisite integration/run-record hook); create
`crates/polyorch-cli/tests/device_cli.rs`; fixture workspace under
`tests/fixtures/device/`; optional script `scripts/ci/test-device-real.sh`.
**Interfaces:** Grammar per §5 (`--device` optional, target-only selectors, list
`--device`, `--device-lock-timeout`, `--confirm` required for stop; `--env`/
`--toolchain` scoped to prerequisite target build only); NDJSON event contract per §5
(valid task ids `device-*`, kind `"device"`, static device planDigest); run records
per §5; `device list`/dry-run JSON shapes per §4; exit table per §5; provenance/events
identity policy per §7; D98 redaction registered-literal scope; static plan/dry-run and
`--frozen` rejection.
- [ ] Step 1: Failing CLI tests: list/--device JSON shape and mixed-host status; dry-run
  static zero fake-tool invocations/zero run records and defined JSON shape; frozen
  rejects all commands/writes nothing; missing binding vs not-selected vs override;
  default device used when `--device` omitted; selector rejection (task/artifact/
  bundle/verb); invalid global flags rejected outside device cmds; `--env`/`--toolchain`
  affect target build prereq but not device tool env resolution; artifact resolution
  failure before device tool; confirmation required/fail-closed for stop; install
  prerequisites + lease + install; run order; stop-app no build; ambiguous/unauthorized/
  offline/not_ready/stopped/timeout/locked/signing/artifact diagnostics + exit codes per
  matrix; cancellation leaves detached device running and releases lease; lockfile bytes
  unchanged; events NDJSON schema/task ids/planDigest/redaction sentinel; run record
  layout `logs/<task>.stdout.log` + provenance identity policy (events no raw
  serial/UDID, provenance raw); list creates no files.
- [ ] Step 2: Verify red.
- [ ] Step 3: Implement CLI flow and wiring; reuse existing JSON/event/error helpers; no
  device tools in plan/dry-run/frozen/list-write paths.
- [ ] Step 4: Run `device_cli` + existing vertical/parallel tests.

#### Task P1-8: P1 docs, diagnostics tooling, schemas/goldens, fixtures and optional lane (diagnostics DEVICE area tooling landed; docs/schemas/fixtures pending)
**Files:** Create `docs/derived/devices.md`; modify `docs/derived/cli.md`,
`docs/derived/adapters.md`, `docs/README.md`, `docs/derived/environment.md` (env/sdk
note), `scripts/ci/check-diagnostics.py` (add `DEVICE` to `AREA_RE`/`CODE_RE`/`OWNER`
map + self-test), generated `docs/governance/diagnostics-registry.md` /
`contract-freeze.md` / coverage/sample goldens, `schemas/query.schema.json`,
`schemas/events.schema.json` (device kind/task ids/planDigest rules),
`schemas/provenance.schema.json` and fixtures/goldens, `scripts/check.sh` only if adding
optional leg, `scripts/ci/README.md`; add fixture matrix and optional
`scripts/ci/test-device-real.sh`.
**Interfaces:** Docs describe profiles/env/sdk_root/developer_dir/artifact table/
commands/safety/capability matrix/exit matrix/limits/daemon side effects/host-specific
path warning; per-command primary-source URL+date table; optional lane uses same
commands against real tools and records tool versions; strict gate runs deterministic
fake-tool tests via `cargo test --workspace --locked` + existing `check.sh --strict`
legs, never calls device tools.
- [ ] Step 1: Extend diagnostics tooling (with self-test negative proof for DEVICE
  area/owner) and schema/query/event/provenance fixtures/goldens via tooling; write
  failing checks where appropriate.
- [ ] Step 2: Add docs/fixtures/optional lane with visible SKIP/BLOCKED on missing tools;
  record primary-source URL+date/tool version capability table.
- [ ] Step 3: Run `cargo test --workspace --locked` and
  `bash scripts/check.sh --strict`; fix doc links, schema golden, diagnostics,
  doc-example, context-budget checks; confirm `test-device-real.sh --self-test` works
  and strict gate invokes zero device tools.

### Phase P2 — Diagnostics, destructive app operations, port forwarding and TUI

#### Task P2-1: `device logs` (one-shot/follow, app filter, redaction, cancel)
- Files: CLI/provider extensions/tests/fixtures; grammar and capability matrix per §8;
  query/event schemas updated.
- Tests: Android one-shot/follow/app filter (`pidof`/`logcat --pid`), app-not-running
  diagnostic (exit 2), bounded lines/escaped control chars/overflow fail-closed,
  registered-literal redaction sentinel (documenting arbitrary logs not redacted),
  cancellation, lease+run record for follow, iOS simulator capability branch +
  unsupported physical branch, `--frozen` rejection, dry-run zero tool calls/no run
  record, fake-tool argv fixtures, exit codes.
- Acceptance: workspace tests + schema/doc/golden updates green in strict gate.

#### Task P2-2: `device uninstall` with confirmation
- Files: provider capability extension, CLI flow, confirmation/TUI reuse, tests.
- Tests: `--confirm` required (CLI/TUI/non-interactive fail-closed), TUI confirm
  appends `--confirm` after revalidation, Android/iOS simulator supported branches,
  capability-gated iOS physical branch, stop/uninstall failure mapping, data-loss
  warning in help/docs, no secrets/raw identity in events/logs vs local provenance,
  `--frozen`/dry-run rules, exit codes, run record.
- Acceptance: destructive-confirm negative proof + fake-tool install/uninstall tests.

#### Task P2-3: `device forward` (Android capability)
- Files: Android provider add/list/remove forwarding, CLI subcommands, tests.
- Tests: add idempotent/conflict (`POLYORCH_DEVICE_FORWARD_CONFLICT` exit 2), remove,
  list structured output from `adb forward --list` filtering exact serial, port
  validation 1..=65535, unsupported on iOS (exit 3), `--frozen`/dry-run, lease+run
  record for add/remove, no lease/run record for list, no shell invocation, docs no
  automatic cleanup promise.
- Acceptance: fake-tool tests + docs/schema updates.

#### Task P2-4: TUI device UX and target-scoped device workflow
- Files: `crates/polyorch-cli/src/tui_action.rs`,
  `crates/polyorch-cli/src/tui_fullscreen.rs`,
  `crates/polyorch-cli/src/tui_fullscreen/tests.rs`,
  `crates/polyorch-cli/src/tui_exec.rs`, `crates/polyorch-cli/tests/tui_exec.rs`,
  `crates/polyorch-cli/tests/tui_view.rs`, fixtures/goldens as needed.
- Behavior: §9 mockup/contracts: additive target Device block preserving all existing
  target actions/keys (`Configure C`, `Build b`, `Test t`, `Pack p`, `Run r`, `Clean c`,
  `Install i`, `Deploy D`); new device actions via Details focus/Enter/Palette without
  key collisions; `Change device` chooser with static-only compatibility disable and
  runtime status text; binding/not-selected/invalid-default/runtime-state matrix per
  §4/§8 (all three app actions open chooser when no effective device); runtime states
  never disable selection/actions (execution re-resolves); refresh F5/Ctrl-R/view.refresh
  in Devices context/chooser triggers explicit device query, outside device context
  workspace-only/zero device tool calls; TUI startup zero queries; dedicated device
  refresh; existing TUI confirmation behavior + revalidation + `--confirm` append;
  TUI `device pair` disabled `(disabled: requires interactive terminal; use CLI)`;
  session override target-scoped/isolated/per-target, removed cleared, incompatible
  profile edit retained-disabled, default change doesn't override session, env/toolchain
  session override forwarded only to target build prerequisites; `TuiExecRequest` device
  field + NDJSON events (`device-*` task ids/kind `device`)/log/cancel integration;
  frozen disables device actions with reason and zero tool calls; mouse parity, `?`
  help/palette ordering/disabled annotations, compact/narrow/`--plain` hides Devices,
  loading/error/empty states, exact status/footer strings, palette mockup flags aligned.
- Tests: PTY/TUI tests for all above plus `Run on device` action mapping/order, existing
  `Run r`/`Install i` unchanged, no config/lockfile write, cancel/release, startup zero
  tool calls, frozen disabled state, error/empty states, confirm-selection invalidation,
  env/toolchain forwarding scope.
- Acceptance: workspace tests + strict gate; fake tools only.

### Phase P3 — Device preparation (existing SDK/runtime prerequisite)

#### Task P3-1: Provision config and `device create/delete/erase`
- Files: config schema extension for P3 closed `provision`/`address` tables (negative
  fixtures + tests, P1 schema still rejects them); provider/CLI create/delete/erase;
  events/lock/provenance; tests/fixtures.
- Contracts: §8 P3 provisioning; create requires installed image/runtime (no
  downloads/network), fail closed on existing object; erase/delete require stopped
  state + `--confirm`; iOS erase `simctl erase`; Android erase boot-wipe-stop per §6/
  Ruling 22 (fixed argv, lease, timeout/cancel partial diagnostic, no file edits);
  confirm-before-lock then post-lock identity/state revalidation (TOCTOU tests); exact
  argv per §6; lease coverage; events/diagnostics/exit codes; `--frozen`/dry-run rules.
- Acceptance: workspace tests + schema/diagnostics/doc updates green.

#### Task P3-2: `device pair/connect`, `doctor --devices` and signing readiness
- Files: provider pair/connect methods, CLI `device pair`/`device connect`,
  `doctor --devices` opt-in, TUI pair disabled entry, tests/fixtures.
- Contracts: §8 P3 pairing/connect: Android profile `address` required at command
  (missing -> `POLYORCH_DEVICE_ADDRESS_REQUIRED` exit 2), pre-pair lease/no inventory
  resolution; default TTY interactive `adb pair <address>` never captures code (non-TTY
  -> `POLYORCH_DEVICE_PAIR_TTY_REQUIRED` exit 2); explicit `--pair-code-stdin` (CLI
  only) reads bounded 6-digit code, passes only native child argv with disclosure;
  sentinel-code tests scan PolyOrch argv/env/config/logs/provenance/lock/TUI screen and
  assert only native child argv contains it; TUI has no code input field and disables
  pairing; iOS pair `devicectl manage pair` interactive (no address), iOS connect
  unsupported (exit 3), `address` forbidden iOS; `doctor` plain never invokes device
  tools (fake-tool purity test), `doctor --devices` explicit opt-in checks
  tools/env/host/profile/artifact-kind/signing readiness without credentials and is
  rejected under `--frozen`/`--dry-run`.
- Acceptance: fake-tool + negative secret/provenance/purity tests; docs updated.

### Phase P4 — Trigger-gated ecosystem (not implemented now)
- No implementation tasks in this plan. Open items require measured demand and a new
  user ruling: third-party device provider protocol extension, remote-host/cloud device
  execution, signing/credential provider, SDK/image/runtime download management,
  split APK/multi-artifact installs, daemon/watch mode, Windows host support, scheduler
  device resource-key integration (Ruling 21).

## Automated Test and Acceptance Matrix (planned)

| Area | Planned tests | Gate |
|---|---|---|
| Config validation | `device_config.rs` valid/invalid fixtures for tables/env/sdk_root/developer_dir/artifact/grammars/ranges; schema fixture checks | `cargo test --workspace --locked`; schema/doc-example/diagnostics scripts; `check.sh --strict` |
| Artifact model | `device_artifacts.rs` kind mapping, `.app` bundle bounds/safe traversal/digest, path-shaped ref resolution/missing/duplicate/mismatch, unchanged existing kinds | workspace tests |
| Model/resolution/diagnostics | `device_model.rs` states/freshness/preconditions/capability/selectors/host seam/exit mapping; diagnostics fixtures | workspace tests + diagnostics/schema-golden checks |
| Lock/spawn | `device_lock.rs` + `device_spawn.rs` hashed filenames/path safety/never-unlink/lease contention/crash; no PDEATHSIG/no reaping/raw log mode/symlink/survival; existing scheduler tests unchanged | workspace tests |
| Android provider | `device_providers_android.rs` exact argv/parse/model normalization/AVD mapping/relaunch/multiline resolve-activity/sdk_root env/sanitization/overflow/redaction sentinel/exit codes | workspace tests |
| Apple provider | `device_providers_ios.rs` exact argv/JSON/runtime normalization/temp safety+cleanup/developer_dir env/capability version table/host guard/overflow/redaction sentinel/exit codes | workspace tests |
| CLI safety/events | `device_cli.rs` frozen/dry-run/list no-writes/confirm/optional `--device`/override/selector/artifact-before-device/lockfile-unchanged/events ids+kind+planDigest/provenance identity policy/redaction/exit matrix/global flag scope | workspace tests + `check.sh --strict` |
| Real devices | Optional `scripts/ci/test-device-real.sh` with visible SKIP/BLOCKED; records tool versions and exact commands; no CI runner dependency in strict gate | Not in strict gate; local run when tools/devices exist |
| P2/P3 | Provider/CLI/TUI tests, schema/query/event/provenance fixtures, pair-code sentinel scans, TUI pair disabled/confirm/revalidation, doctor purity tests, Android erase boot-wipe-stop tests | workspace tests + `check.sh --strict` |

Negative-proof obligations (must be observed red then restored green before claiming
completion): plan/frozen/plain-doctor invoking zero tools; list/dry-run zero files;
ambiguous device fails; stopped app op returns NOT_READY; multi-process lease
contention + hashed filename traversal rejection; lock dir symlink/foreign owner/mode
rejected; never unlink lock file; detached emulator has no PDEATHSIG/survives parent
exit + raw log mode/symlink; boot timeout leaves device running; missing confirm fails
closed; pairing code sentinel never in PolyOrch argv/log/provenance/config/lock/TUI
screen and TUI pairing disabled; lockfile unchanged; iOS non-macOS host fails; wrong
artifact kind/ref/verb/missing/duplicate/oversize bundle fails before device tool;
missing env config error/tool diagnostic; config injection payloads rejected;
malformed/oversize tool output escaped and fails closed; P3 create missing runtime
fails without download; Android erase timeout/cancel partial diagnostic; TUI
frozen/refresh/session override isolation/env-forwarding scope tests.

## Verification Commands (planned)

```bash
cargo test --workspace --locked
bash scripts/check.sh --strict
python3 scripts/ci/check-diagnostics.py --self-test && python3 scripts/ci/check-diagnostics.py
python3 scripts/ci/validate-schemas.py --self-test && python3 scripts/ci/validate-schemas.py
python3 scripts/ci/check-schema-golden.py --self-test && python3 scripts/ci/check-schema-golden.py
python3 scripts/ci/check-doc-examples.py
bash scripts/ci/test-device-real.sh --self-test
# Optional real lane when adb/emulator/xcrun and devices exist:
bash scripts/ci/test-device-real.sh
```

## Open Items / Deferred Decisions

- Remote-host/cloud device farms: outside this plan (P4 trigger or separate track).
- Scheduler device resource-key integration: deferred per Ruling 21 until a real
  multi-device scheduled-action need exists.
- SDK/system image/runtime download/install and signing/credential management: outside
  P3; P3 requires existing prepared environment and delegates signing to Xcode/Gradle.
- Third-party iOS helpers (`libimobiledevice`, `iproxy`): not built-in; user `[actions]`
  escape hatch only.
- Split APK / multi-artifact installs, device log persistence beyond run artifacts,
  automatic port-forward cleanup, device state caching/daemon/watch: deferred.
- Real Android/iOS device evidence, named platform CI runners, and CPU/memory
  measurements for device operations (no trigger assessment yet): deferred; strict
  gate uses `cargo test --workspace --locked` + `check.sh --strict` fake-tool tests.
- Exact Xcode version capability differences for `devicectl` process termination,
  physical uninstall/logs, simulator log commands, Android erase/AVD prompts: implement
  capability-gated/version-table-driven with fake-tool contracts; verify on a macOS /
  Android host in the optional lane; default unsupported until recorded; never fake
  unsupported behavior.
- Per-command primary-source URL+date/tool-version table recorded in
  `docs/derived/devices.md` during P1-8 (C2 traceability); research above is the
  starting source list.
- Windows host support and non-Unix lock fallback: out of scope (P1-P3 Unix only; fail
  closed with diagnostic); revisit only with a new ruling.
- Device session selection behavior for future non-TUI clients/interactive shells:
  session-only in TUI; CLI override only; no persistent state.
- D98 redaction scope is registered literal secrets only; arbitrary log content is not
  generically redacted; detached raw emulator console log is explicitly exempt.
