use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_workspace(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "polyorch-device-p2-{tag}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_exec(path: &Path, body: &str) {
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn android_tools(ws: &Path) -> (PathBuf, PathBuf) {
    let bin = ws.join("fake-bin");
    fs::create_dir_all(&bin).unwrap();
    let log = ws.join("calls.log");
    let log_s = log.to_string_lossy().to_string();
    let adb = format!(
        r#"#!/bin/sh
echo "adb $@" >> "{log_s}"
case "$*" in
  "devices -l") printf 'List of devices attached\nemulator-5554\tdevice product:sdk model:Pixel_8 device:emu\n' ;;
  "-s emulator-5554 emu avd name") printf 'Pixel_8_API_35\nOK\n' ;;
  "-s emulator-5554 shell getprop sys.boot_completed") printf '1\n' ;;
  "-s emulator-5554 shell pidof com.example.app") printf '1234\n' ;;
  "-s emulator-5554 logcat -d -t 200 -v threadtime --pid=1234") printf 'log-line-ok\n' ;;
  "-s emulator-5554 forward --list") printf 'emulator-5554 tcp:8080 tcp:9090\n' ;;
  *"resolve-activity --brief"*) printf 'priority=0\ncom.example.app/.MainActivity\n' ;;
  *"install -r"*) printf 'Success\n' ;;
  "pair 10.0.0.7:37123 123456") printf 'Successfully paired to 10.0.0.7:37123\n' ;;
  *) exit 0 ;;
esac
"#
    );
    write_exec(&bin.join("adb"), &adb);
    let emulator = format!(
        r#"#!/bin/sh
echo "emulator $@" >> "{log_s}"
case "$1" in
  -list-avds) printf 'Pixel_8_API_35\n' ;;
  *) sleep 0.05 ;;
esac
"#
    );
    write_exec(&bin.join("emulator"), &emulator);
    (bin, log)
}

fn base_config(extra: &str) -> String {
    format!(
        r#"[workspace]
name = "p2test"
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
selector = {{ avd = "Pixel_8_API_35" }}
timeout_secs = 1

[targets.app]
adapter = "gradle"
manifest = "app/build.gradle"
package = "app"

[targets.app.device]
device = "pixel_avd"
artifact = {{ kind = "apk", verb = "build", ref = "artifact:app/app-debug.apk" }}
app_id = "com.example.app"
activity = ".MainActivity"
{extra}
"#
    )
}

fn run_stdin(ws: &Path, bin: &Path, args: &[&str], stdin: Option<&str>) -> std::process::Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_polyorch"));
    cmd.args(args)
        .current_dir(ws)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("HOME", ws);
    if let Some(input) = stdin {
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn().unwrap();
        child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        child.wait_with_output().unwrap()
    } else {
        cmd.stdin(Stdio::null()).output().unwrap()
    }
}

#[test]
fn uninstall_forward_logs_and_doctor_devices() {
    let ws = temp_workspace("p2");
    let (bin, log) = android_tools(&ws);
    fs::write(ws.join("polyorch.toml"), base_config("")).unwrap();
    fs::write(ws.join("app-debug.apk"), b"apk").unwrap();

    let out = run_stdin(&ws, &bin, &["device", "uninstall", "app"], None);
    assert_eq!(out.status.code(), Some(2), "uninstall needs confirm: {out:?}");
    let out = run_stdin(&ws, &bin, &["device", "uninstall", "app", "--confirm"], None);
    assert!(out.status.success(), "uninstall: {out:?}");
    assert!(fs::read_to_string(&log).unwrap().contains("uninstall com.example.app"));

    fs::write(&log, "").unwrap();
    let out = run_stdin(
        &ws,
        &bin,
        &["device", "forward", "add", "pixel_avd", "--local", "8080", "--remote", "9090"],
        None,
    );
    assert!(out.status.success(), "forward add idempotent: {out:?}");
    let out = run_stdin(
        &ws,
        &bin,
        &["device", "forward", "add", "pixel_avd", "--local", "8080", "--remote", "9091"],
        None,
    );
    assert_eq!(out.status.code(), Some(2), "conflict: {out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("POLYORCH_DEVICE_FORWARD_CONFLICT"), "{stderr}");

    let out = run_stdin(&ws, &bin, &["device", "logs", "app", "--json"], None);
    assert!(out.status.success(), "logs: {out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("log-line-ok"), "{stdout}");

    let out = run_stdin(&ws, &bin, &["doctor", "--devices", "--json"], None);
    assert!(out.status.success(), "doctor --devices: {out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("doctor-devices"), "{stdout}");
    assert!(stdout.contains("\"ok\":true"), "{stdout}");

    // Mutating commands created a run record/provenance.
    let runs = ws.join(".polyorch").join("runs");
    let found = fs::read_dir(&runs)
        .unwrap()
        .flatten()
        .any(|e| e.path().join("provenance.json").is_file());
    assert!(found, "run record should exist under {runs:?}");
}

#[test]
fn pair_requires_tty_or_explicit_stdin() {
    let ws = temp_workspace("pair");
    let (bin, log) = android_tools(&ws);
    let extra = r#"
[devices.lab_phone]
provider = "android"
kind = "physical"
selector = { serial = "10.0.0.7:5555" }
address = "10.0.0.7:37123"
"#;
    fs::write(ws.join("polyorch.toml"), base_config(extra)).unwrap();

    let out = run_stdin(&ws, &bin, &["device", "pair", "lab_phone"], None);
    assert_eq!(out.status.code(), Some(2), "non-tty pair: {out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("PAIR_TTY_REQUIRED"), "{stderr}");

    let out = run_stdin(
        &ws,
        &bin,
        &["device", "pair", "lab_phone", "--pair-code-stdin"],
        Some("123456\n"),
    );
    assert!(out.status.success(), "pair stdin: {out:?}");
    let calls = fs::read_to_string(&log).unwrap();
    assert!(calls.contains("pair 10.0.0.7:37123 123456"), "{calls}");
}

#[test]
fn ios_simulator_run_and_logs_with_fake_xcrun() {
    let ws = temp_workspace("ios");
    let bin = ws.join("fake-bin");
    fs::create_dir_all(&bin).unwrap();
    let log = ws.join("calls.log");
    let log_s = log.to_string_lossy().to_string();
    let xcrun = format!(
        r#"#!/bin/sh
echo "xcrun $@" >> "{log_s}"
case "$*" in
  "simctl list devices --json") printf '{{"devices":{{"iOS-17-5":[{{"udid":"11111111-1111-1111-1111-111111111111","name":"iPhone 15","state":"Booted"}}]}}}}\n' ;;
  "devicectl list devices --json-output "*) printf '{{"devices":[]}}\n' > "$5" ;;
  "simctl spawn 11111111-1111-1111-1111-111111111111 log show --last 200s") printf 'ios-log-ok\n' ;;
  *) exit 0 ;;
esac
"#
    );
    write_exec(&bin.join("xcrun"), &xcrun);
    fs::create_dir_all(ws.join("MyApp.app")).unwrap();
    fs::write(ws.join("MyApp.app").join("Info.plist"), b"plist").unwrap();
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "iostest"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "system"
exec = "host"

[env.system]
provider = "system"

[exec.host]
provider = "host"

[devices.iphone_sim]
provider = "ios"
kind = "simulator"
selector = { match = { name = "iPhone 15", runtime = "iOS-17-5" } }
timeout_secs = 1

[targets.ios_app]
adapter = "swiftpm"
manifest = "Package.swift"
package = "MyApp"

[targets.ios_app.device]
device = "iphone_sim"
artifact = { kind = "app", verb = "build", ref = "artifact:ios_app/MyApp.app" }
app_id = "com.example.app"
"#,
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_polyorch"))
            .args(args)
            .current_dir(&ws)
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("HOME", &ws)
            .env("POLYORCH_TEST_HOST_PLATFORM", "macos")
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    let out = run(&["device", "run", "ios_app"]);
    assert!(out.status.success(), "ios run: {out:?}");
    let calls = fs::read_to_string(&log).unwrap();
    assert!(calls.contains("simctl install 11111111-1111-1111-1111-111111111111"), "{calls}");
    assert!(calls.contains("simctl launch --terminate-running-process"), "{calls}");
    let out = run(&["device", "logs", "ios_app"]);
    assert!(out.status.success(), "ios logs: {out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("ios-log-ok"));
}
