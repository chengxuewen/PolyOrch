# Device and Simulator Lifecycle

> Product surface for local device/simulator deployment, run and lifecycle
> operations. Design/adjudication record and detailed contracts live in
> [`../plans/device-lifecycle/PLAN.md`](../plans/device-lifecycle/PLAN.md).

## Scope

PolyOrch provides a built-in device face over official Android and Apple command-line
tools for host-attached simulators/emulators and physical devices (USB or already
connected LAN-wireless). Remote hosts, cloud device farms, SDK/image downloads and
signing/credential management are out of scope.

Tools resolve from the selected profile's `env` binding clean PATH (profile `env` ->
`[defaults].env`); no ambient host PATH fallback. Declare `[env.<id>] provider =
"system"` explicitly to use host-installed SDK/Xcode tools. Optional `sdk_root`
(Android) and `developer_dir` (iOS) supply non-default SDK/Xcode roots and are injected
only into device child env (`ANDROID_HOME`/`ANDROID_SDK_ROOT`, `DEVELOPER_DIR`).

## Configuration

```toml
[workspace]
name = "device-demo"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "system"
exec = "host"

[env.system]
provider = "system"

[exec.host]
provider = "host"

[devices.pixel_avd]
provider = "android"          # android | ios
kind = "emulator"             # emulator | simulator | physical
selector = { avd = "Pixel_8_API_35" }
env = "system"                # required via profile/defaults env
sdk_root = "/opt/android-sdk" # optional, android only
boot_args = ["-no-window"]    # optional allowlist, android emulator only
timeout_secs = 300

[targets.app]
adapter = "gradle"
manifest = "app/build.gradle"
package = "app"

[targets.app.device]
device = "pixel_avd"          # optional default profile; --device overrides
artifact = { kind = "apk", verb = "build", ref = "artifact:app/app-debug.apk" }
app_id = "com.example.app"
activity = ".MainActivity"    # optional Android component
```

Binding kinds map to internal artifact kinds: `apk` -> `android-apk` (single `.apk`
file), `app` -> `ios-app` (`.app` directory bundle). `.app` bundles are bounded
(depth <=8, entries <=4096, total bytes <=4GiB), reject symlinks/special files and
compute a canonical digest. P3 profiles add `address = "host:port"` (Android physical
pair/connect) and `provision = { device, system_image }` (Android emulator) or
`{ device_type, runtime }` (iOS simulator).

## Commands

```text
polyorch device list [--device <id>] [--json]
polyorch device start <device-id>
polyorch device stop <device-id> --confirm
polyorch device install <target-id> [--device <id>]
polyorch device run <target-id> [--device <id>]
polyorch device stop-app <target-id> [--device <id>]
polyorch device logs <target-id> [--device <id>] [--follow] [--lines N] [--json]
polyorch device uninstall <target-id> [--device <id>] --confirm
polyorch device forward add <device-id> --local <port> --remote <port>
polyorch device forward remove <device-id> --local <port>
polyorch device forward list <device-id> [--json]
polyorch device create <device-id>
polyorch device delete <device-id> --confirm
polyorch device erase <device-id> --confirm
polyorch device pair <device-id> [--pair-code-stdin]
polyorch device connect <device-id>
polyorch doctor --devices
```

- `plan`/`--dry-run` is static: no device tools, builds, run records or workspace
  writes. `device list` is an explicit query that may start vendor daemons and writes
  no workspace files/run records. `--frozen` rejects every `device` command and
  `doctor --devices`.
- Destructive commands (`stop`, `uninstall`, `delete`, `erase`) require `--confirm` on
  CLI; missing confirmation fails closed (exit 2).
- Device operations use a host-wide per-UID advisory lease with `sha256(identity)`
  lock filenames; lock files are never unlinked. Same identity serializes across
  processes; distinct identities are independent. Detached emulators survive PolyOrch
  exit and write a 0600 raw log under `.polyorch/runs/<run-id>/logs/`.
- Mutating commands write a run record (`events.ndjson`, `provenance.json`) under
  `.polyorch/runs/`; events/logs carry profile id/provider/kind, while raw serial/UDID
  identity stays in owner-only local provenance and explicit `--json` query fields.
- D98 redaction applies to registered literal secrets only; detached raw emulator
  console logs are explicitly exempt from redaction/bounding.

## Platform capabilities (official tools only)

| Operation | Android emulator | Android physical | iOS simulator | iOS physical |
|---|---|---|---|---|
| list/status | yes | yes | yes | yes (macOS host) |
| start/stop | yes | unsupported | yes (headless) | unsupported |
| install/run/stop-app | yes | yes | yes | yes (`stop-app` capability-gated) |
| logs | yes | yes | capability-gated | unsupported |
| uninstall | yes | yes | yes | capability-gated |
| forward | yes | yes | unsupported | unsupported |
| create/delete/erase | yes (existing image) | n/a | yes (existing runtime) | n/a |
| pair/connect | n/a | `address` + native interactive pairing / `--pair-code-stdin` connect | n/a | pair (`devicectl manage pair`), connect unsupported |

Android erase is a bounded boot-wipe-stop flow (`emulator -avd <name> -wipe-data
-no-window`, wait boot, `adb emu kill`); timeout/cancel reports partial/possibly
running state. iOS requires a macOS host; other hosts report
`POLYORCH_DEVICE_UNSUPPORTED_HOST` (exit 3). Exit codes follow the existing CLI matrix
(1 runtime/timeout/cancel/lock wait, 2 usage/config/frozen/tool-missing/prerequisite
unmet, 3 unsupported host/capability with no task executed).

## Diagnostics and limits

`POLYORCH_DEVICE_*` codes are registered in `schemas/diagnostics.json` (area `DEVICE`)
with generated registry docs/fixtures. Real tool versions differ across hosts; providers
parse JSON only for `simctl --json`/`devicectl --json-output`, use bounded line grammars
elsewhere and fail closed on overflow/malformed output. Real-device verification is an
optional lane (`scripts/ci/test-device-real.sh`), not part of `check.sh --strict`.
Split APK/multi-artifact installs, remote hosts/cloud devices, SDK/image downloads,
signing credential management, Windows host locking and TUI device UX (P2) remain
deferred or in progress per the plan.
