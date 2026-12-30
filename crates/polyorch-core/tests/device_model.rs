use polyorch_config::Config;
use polyorch_core::device::*;

fn profile(toml: &str) -> polyorch_config::DeviceProfile {
    let src = format!(
        r#"
[workspace]
name = "acme"
schema = 1
polyorch = ">=0.1,<0.2"
[defaults]
env = "system"
exec = "host"
[env.system]
provider = "system"
[exec.host]
provider = "host"
{toml}
"#
    );
    Config::parse(&src)
        .unwrap()
        .devices
        .values()
        .next()
        .unwrap()
        .clone()
}

fn item(provider: &str, kind: &str, id: &str, state: DeviceState) -> DeviceInventoryItem {
    DeviceInventoryItem {
        identity: canonical_identity(provider, kind, id),
        provider: provider.into(),
        kind: kind.into(),
        state,
        avd: None,
        serial: None,
        udid: None,
        model: None,
        api_level: None,
        name: None,
        runtime: None,
        os_version: None,
    }
}

#[test]
fn exact_selector_resolution_and_ambiguity() {
    let p = profile(
        r#"[devices.d]
provider = "android"
kind = "emulator"
selector = { avd = "Pixel_8" }"#,
    );
    let mut a = item("android", "emulator", "Pixel_8", DeviceState::Ready);
    a.avd = Some("Pixel_8".into());
    let mut b = item("android", "emulator", "Other", DeviceState::Ready);
    b.avd = Some("Other".into());
    assert_eq!(
        resolve_device(&p, &[a.clone(), b.clone()]),
        DeviceResolution::Single(a)
    );
    assert_eq!(resolve_device(&p, &[b.clone()]), DeviceResolution::NotFound);
}

#[test]
fn match_selector_normalizes_model_and_runtime() {
    let p = profile(
        r#"[devices.d]
provider = "android"
kind = "physical"
selector = { match = { model = "Pixel 8", api_level = 35 } }"#,
    );
    let mut a = item("android", "physical", "R58M", DeviceState::Ready);
    a.model = Some("Pixel_8".into());
    a.api_level = Some(35);
    let mut b = item("android", "physical", "R59M", DeviceState::Ready);
    b.model = Some("Pixel_8".into());
    b.api_level = Some(35);
    assert_eq!(
        resolve_device(&p, &[a.clone(), b.clone()]),
        DeviceResolution::Ambiguous(vec![a.clone(), b])
    );
    let p2 = profile(
        r#"[devices.s]
provider = "ios"
kind = "simulator"
selector = { match = { runtime = "iOS-17-5" } }"#,
    );
    let mut sim = item(
        "ios",
        "simulator",
        "11111111-1111-1111-1111-111111111111",
        DeviceState::Stopped,
    );
    sim.runtime = Some("com.apple.CoreSimulator.SimRuntime.iOS-17-5".into());
    assert!(matches!(
        resolve_device(&p2, &[sim]),
        DeviceResolution::Single(_)
    ));
}

#[test]
fn states_and_preconditions() {
    assert_eq!(map_android_state("device"), DeviceState::Ready);
    assert_eq!(map_android_state("unauthorized"), DeviceState::Unauthorized);
    assert_eq!(map_android_state("no permissions"), DeviceState::Offline);
    assert_eq!(map_ios_state("Booted"), DeviceState::Ready);
    assert_eq!(map_ios_state("Shutdown"), DeviceState::Stopped);
    assert_eq!(
        precondition_error(DeviceOperation::Install, DeviceState::Stopped),
        Some("POLYORCH_DEVICE_NOT_READY")
    );
    assert_eq!(
        precondition_error(DeviceOperation::Install, DeviceState::Ready),
        None
    );
    assert_eq!(
        precondition_error(DeviceOperation::Erase, DeviceState::Ready),
        Some("POLYORCH_DEVICE_DEVICE_RUNNING")
    );
    assert_eq!(
        precondition_error(DeviceOperation::Stop, DeviceState::Stopped),
        None
    );
    assert!(artifact_kind_compatible("apk", "android"));
    assert!(artifact_kind_compatible("app", "ios"));
    assert!(!artifact_kind_compatible("apk", "ios"));
}

#[test]
fn exit_code_mapping_matches_cli_matrix() {
    assert_eq!(exit_code_for_code("POLYORCH_DEVICE_OPERATION_FAILED"), 1);
    assert_eq!(exit_code_for_code("POLYORCH_DEVICE_BOOT_TIMEOUT"), 1);
    assert_eq!(exit_code_for_code("POLYORCH_DEVICE_LOCKED"), 1);
    assert_eq!(exit_code_for_code("POLYORCH_DEVICE_TOOL_MISSING"), 2);
    assert_eq!(exit_code_for_code("POLYORCH_DEVICE_NOT_READY"), 2);
    assert_eq!(exit_code_for_code("POLYORCH_DEVICE_UNSUPPORTED_HOST"), 3);
    assert_eq!(
        exit_code_for_code("POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY"),
        3
    );
}
