use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_workspace(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "polyorch-device-cli-{tag}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_exec(path: &Path, body: &str) {
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn setup(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
    let ws = temp_workspace(tag);
    let bin = ws.join("fake-bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "devtest"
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
provider = "android"
kind = "emulator"
selector = { avd = "Pixel_8_API_35" }
timeout_secs = 1

[targets.app]
adapter = "gradle"
manifest = "app/build.gradle"
package = "app"

[targets.app.device]
device = "pixel_avd"
artifact = { kind = "apk", verb = "build", ref = "artifact:app/app-debug.apk" }
app_id = "com.example.app"
activity = ".MainActivity"
"#,
    )
    .unwrap();
    fs::write(ws.join("app-debug.apk"), b"fake-apk").unwrap();
    let log = ws.join("calls.log");
    let log_display = log.to_string_lossy().to_string();
    let adb = format!(
        r#"#!/bin/sh
echo "adb $@" >> "{log_display}"
case "$*" in
  "devices -l") printf 'List of devices attached\nemulator-5554\tdevice product:sdk model:Pixel_8 device:emu\n' ;;
  "-s emulator-5554 emu avd name") printf 'Pixel_8_API_35\nOK\n' ;;
  "-s emulator-5554 shell getprop sys.boot_completed") printf '1\n' ;;
  *"resolve-activity --brief"*) printf 'priority=0\ncom.example.app/.MainActivity\n' ;;
  *"install -r"*) printf 'Success\n' ;;
  *"emu kill"*) printf 'OK\n' ;;
  *) exit 0 ;;
esac
"#
    );
    write_exec(&bin.join("adb"), &adb);
    let emulator = format!(
        r#"#!/bin/sh
echo "emulator $@" >> "{log_display}"
case "$1" in
  -list-avds) printf 'Pixel_8_API_35\n' ;;
  *) sleep 0.05 ;;
esac
"#
    );
    write_exec(&bin.join("emulator"), &emulator);
    (ws, bin, log)
}

fn run(ws: &Path, bin: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_polyorch"))
        .args(args)
        .current_dir(ws)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("HOME", ws)
        .output()
        .unwrap()
}

fn read_log(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

#[test]
fn device_list_run_stop_app_and_confirmation() {
    let (ws, bin, log) = setup("basic");
    let out = run(&ws, &bin, &["device", "list", "--json"]);
    assert!(out.status.success(), "list: {out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"state\":\"ready\""), "{stdout}");
    assert!(stdout.contains("pixel_avd"), "{stdout}");

    let out = run(&ws, &bin, &["device", "run", "app"]);
    assert!(out.status.success(), "run: {out:?}");
    let calls = read_log(&log);
    assert!(calls.contains("install -r"), "{calls}");
    assert!(
        calls.contains("am start -W -S -n com.example.app/.MainActivity"),
        "{calls}"
    );

    fs::write(&log, "").unwrap();
    let out = run(&ws, &bin, &["device", "stop-app", "app"]);
    assert!(out.status.success(), "stop-app: {out:?}");
    let calls = read_log(&log);
    assert!(calls.contains("am force-stop com.example.app"), "{calls}");

    fs::write(&log, "").unwrap();
    let out = run(&ws, &bin, &["device", "stop", "pixel_avd"]);
    assert_eq!(out.status.code(), Some(2), "stop without confirm: {out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("POLYORCH_DEVICE_CONFIRMATION_REQUIRED"),
        "{stderr}"
    );
    assert!(read_log(&log).is_empty(), "no tool call without confirm");

    let out = run(&ws, &bin, &["device", "stop", "pixel_avd", "--confirm"]);
    assert!(out.status.success(), "stop confirm: {out:?}");
    let calls = read_log(&log);
    assert!(calls.contains("-s emulator-5554 emu kill"), "{calls}");
}

#[test]
fn device_frozen_and_dry_run_do_not_call_tools_or_write() {
    let (ws, bin, log) = setup("purity");
    let out = run(&ws, &bin, &["device", "run", "app", "--dry-run", "--json"]);
    assert!(out.status.success(), "dry-run: {out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\"deviceState\":\"queried-at-execution\""),
        "{stdout}"
    );
    assert!(read_log(&log).is_empty(), "dry-run must not call tools");
    assert!(
        !ws.join(".polyorch").exists(),
        "dry-run must not write state"
    );

    fs::write(&log, "").unwrap();
    let out = run(&ws, &bin, &["device", "list", "--frozen"]);
    assert_eq!(out.status.code(), Some(2), "frozen: {out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("POLYORCH_DEVICE_FROZEN_UNSUPPORTED"),
        "{stderr}"
    );
    assert!(read_log(&log).is_empty(), "frozen must not call tools");
}

#[test]
fn device_selector_rejects_non_target_and_missing_device() {
    let (ws, bin, _log) = setup("selectors");
    let out = run(&ws, &bin, &["device", "run", "task:foo"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let out = run(&ws, &bin, &["device", "run", "app", "--device", "missing"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
}
