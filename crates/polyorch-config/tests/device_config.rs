use polyorch_config::Config;

fn base(extra: &str) -> String {
    format!(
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

[targets.app]
adapter = "gradle"
manifest = "app/build.gradle"
package = "app"

{extra}
"#
    )
}

fn parse(extra: &str) -> Result<Config, polyorch_config::ConfigError> {
    Config::parse(&base(extra))
}

fn err_code(extra: &str) -> String {
    parse(extra).expect_err("config should fail").code
}

#[test]
fn valid_device_tables_parse() {
    let cfg = parse(
        r#"
[devices.pixel_avd]
provider = "android"
kind = "emulator"
selector = { avd = "Pixel_8_API_35" }
env = "system"
sdk_root = "/opt/android-sdk"
boot_args = ["-no-window"]
timeout_secs = 300

[devices.iphone_sim]
provider = "ios"
kind = "simulator"
selector = { match = { name = "iPhone 15", runtime = "com.apple.CoreSimulator.SimRuntime.iOS-17-5" } }
developer_dir = "/Applications/Xcode-16.app/Contents/Developer"

[targets.app.device]
device = "pixel_avd"
artifact = { kind = "apk", verb = "build", ref = "artifact:app/app-debug.apk" }
app_id = "com.example.app"
activity = ".MainActivity"
"#,
    )
    .unwrap();
    let p = &cfg.devices["pixel_avd"];
    assert_eq!(p.provider, "android");
    assert_eq!(p.selector.avd.as_deref(), Some("Pixel_8_API_35"));
    assert_eq!(p.sdk_root.as_deref(), Some("/opt/android-sdk"));
    let b = cfg.targets["app"].device.as_ref().unwrap();
    assert_eq!(b.device.as_deref(), Some("pixel_avd"));
    assert_eq!(b.artifact.kind, "apk");
    assert_eq!(b.artifact.ref_, "artifact:app/app-debug.apk");
}

#[test]
fn device_requires_resolved_env_binding() {
    let cfg = parse(
        r#"
[devices.pixel_avd]
provider = "android"
kind = "emulator"
selector = { avd = "Pixel_8_API_35" }

[targets.app.device]
artifact = { kind = "apk", verb = "build", ref = "app-debug.apk" }
app_id = "com.example.app"
"#,
    )
    .unwrap();
    assert!(cfg.devices["pixel_avd"].env.is_none());

    let no_defaults = r#"
[workspace]
name = "acme"
schema = 1
polyorch = ">=0.1,<0.2"
[exec.host]
provider = "host"
[env.system]
provider = "system"
[targets.app]
adapter = "gradle"
manifest = "app/build.gradle"
package = "app"
[devices.pixel_avd]
provider = "android"
kind = "emulator"
selector = { avd = "Pixel_8_API_35" }
"#;
    let e = Config::parse(no_defaults).expect_err("missing env");
    assert_eq!(e.code, "POLYORCH_CONFIG_MISSING_KEY");
}

#[test]
fn device_unknown_env_and_unknown_device_fail() {
    assert_eq!(
        err_code(
            r#"
[devices.pixel_avd]
provider = "android"
kind = "emulator"
selector = { avd = "Pixel_8_API_35" }
env = "missing"
"#
        ),
        "POLYORCH_CONFIG_UNKNOWN_REF"
    );
    assert_eq!(
        err_code(
            r#"
[targets.app.device]
device = "missing"
artifact = { kind = "apk", verb = "build", ref = "app-debug.apk" }
app_id = "com.example.app"
"#
        ),
        "POLYORCH_CONFIG_UNKNOWN_REF"
    );
}

#[test]
fn device_closed_keys_and_p3_fields() {
    assert_eq!(
        err_code(
            r#"
[devices.pixel_avd]
provider = "android"
kind = "emulator"
selector = { avd = "Pixel_8_API_35" }
unknown = true
"#
        ),
        "POLYORCH_CONFIG_UNKNOWN_KEY"
    );
    parse(
        r#"
[devices.lab_phone]
provider = "android"
kind = "physical"
selector = { serial = "R58M123" }
address = "10.0.0.7:37123"
"#,
    )
    .unwrap();
    parse(
        r#"
[devices.pixel_avd]
provider = "android"
kind = "emulator"
selector = { avd = "Pixel_8_API_35" }
provision = { device = "pixel_8", system_image = "system-images;android-35;google_apis;x86_64" }
"#,
    )
    .unwrap();
    assert_eq!(
        err_code(
            r#"
[devices.lab_phone]
provider = "android"
kind = "physical"
selector = { serial = "R58M123" }
address = "bad address"
"#
        ),
        "POLYORCH_CONFIG_INVALID_VALUE"
    );
    assert_eq!(
        err_code(
            r#"
[devices.d]
provider = "ios"
kind = "simulator"
selector = { udid = "11111111-1111-1111-1111-111111111111" }
address = "10.0.0.7:37123"
"#
        ),
        "POLYORCH_CONFIG_INVALID_VALUE"
    );
    assert_eq!(
        err_code(
            r#"
[devices.d]
provider = "android"
kind = "emulator"
selector = { avd = "A" }
provision = { device = "pixel_8" }
"#
        ),
        "POLYORCH_CONFIG_INVALID_VALUE"
    );
}

#[test]
fn device_provider_kind_matrix_and_selector_shapes() {
    for bad in [
        r#"[devices.d]
provider = "windows"
kind = "emulator"
selector = { avd = "A" }"#,
        r#"[devices.d]
provider = "android"
kind = "simulator"
selector = { avd = "A" }"#,
        r#"[devices.d]
provider = "android"
kind = "emulator"
selector = { serial = "abc" }"#,
        r#"[devices.d]
provider = "android"
kind = "emulator"
selector = { avd = "-bad" }"#,
        r#"[devices.d]
provider = "android"
kind = "emulator"
selector = { avd = "a/b" }"#,
        r#"[devices.d]
provider = "android"
kind = "emulator"
selector = { avd = "A", udid = "11111111-1111-1111-1111-111111111111" }"#,
        r#"[devices.d]
provider = "android"
kind = "emulator"
selector = { avd = "A", match = { model = "Pixel 8" } }"#,
        r#"[devices.d]
provider = "android"
kind = "physical"
selector = { serial = "abc", match = { model = "Pixel 8" } }"#,
        r#"[devices.d]
provider = "android"
kind = "physical"
selector = { match = { model = "Pixel 8", runtime = "iOS-17-5" } }"#,
        r#"[devices.d]
provider = "android"
kind = "physical"
selector = { match = { api_level = 0 } }"#,
        r#"[devices.d]
provider = "ios"
kind = "simulator"
selector = { udid = "not-a-uuid" }"#,
        r#"[devices.d]
provider = "ios"
kind = "simulator"
selector = { match = {} }"#,
        r#"[devices.d]
provider = "ios"
kind = "physical"
selector = { match = { name = "-bad" } }"#,
    ] {
        assert_eq!(err_code(bad), "POLYORCH_CONFIG_INVALID_VALUE", "{bad}");
    }

    for good in [
        r#"[devices.d]
provider = "android"
kind = "physical"
selector = { serial = "emulator-5554" }"#,
        r#"[devices.d]
provider = "android"
kind = "physical"
selector = { match = { model = "Pixel 8", api_level = 35 } }"#,
        r#"[devices.d]
provider = "ios"
kind = "simulator"
selector = { udid = "11111111-1111-1111-1111-111111111111" }"#,
        r#"[devices.d]
provider = "ios"
kind = "simulator"
selector = { match = { name = "iPhone 15", runtime = "iOS-17-5" } }"#,
        r#"[devices.d]
provider = "ios"
kind = "physical"
selector = { match = { name = "My iPhone", os_version = "18.0" } }"#,
    ] {
        parse(good).unwrap_or_else(|e| panic!("{good}: {e}"));
    }
}

#[test]
fn device_boot_args_sdk_paths_and_timeout_bounds() {
    for bad in [
        r#"[devices.d]
provider = "android"
kind = "emulator"
selector = { avd = "A" }
boot_args = ["-port", "5556"]"#,
        r#"[devices.d]
provider = "android"
kind = "emulator"
selector = { avd = "A" }
boot_args = ["-wipe-data"]"#,
        r#"[devices.d]
provider = "android"
kind = "emulator"
selector = { avd = "A" }
boot_args = ["-no-window", "-no-window"]"#,
        r#"[devices.d]
provider = "android"
kind = "physical"
selector = { serial = "abc" }
boot_args = ["-no-window"]"#,
        r#"[devices.d]
provider = "android"
kind = "emulator"
selector = { avd = "A" }
sdk_root = "relative/sdk""#,
        r#"[devices.d]
provider = "android"
kind = "emulator"
selector = { avd = "A" }
sdk_root = "/opt/../sdk""#,
        r#"[devices.d]
provider = "android"
kind = "emulator"
selector = { avd = "A" }
developer_dir = "/Applications/Xcode.app/Contents/Developer""#,
        r#"[devices.d]
provider = "ios"
kind = "simulator"
selector = { udid = "11111111-1111-1111-1111-111111111111" }
sdk_root = "/opt/android-sdk""#,
        r#"[devices.d]
provider = "android"
kind = "emulator"
selector = { avd = "A" }
timeout_secs = 0"#,
        r#"[devices.d]
provider = "android"
kind = "emulator"
selector = { avd = "A" }
timeout_secs = 3601"#,
    ] {
        let code = err_code(bad);
        assert!(
            code == "POLYORCH_CONFIG_INVALID_VALUE" || code == "POLYORCH_CONFIG_INVALID_PATH",
            "{bad}: {code}"
        );
    }
}

#[test]
fn device_binding_artifact_grammar_and_activity_rules() {
    let good_refs = [
        "artifact:app/app-debug.apk",
        "artifact:app/build/outputs/apk/debug/app-debug.apk",
        "app-debug.apk",
        "build/MyApp.app",
    ];
    for r in good_refs {
        parse(&format!(
            r#"
[targets.app.device]
artifact = {{ kind = "apk", verb = "build", ref = "{r}" }}
app_id = "com.example.app"
"#
        ))
        .unwrap_or_else(|e| panic!("{r}: {e}"));
    }
    for bad in [
        r#"artifact = { kind = "apk", verb = "build", ref = "artifact:other/app.apk" }"#,
        r#"artifact = { kind = "apk", verb = "build", ref = "artifact:app/../escape" }"#,
        r#"artifact = { kind = "apk", verb = "build", ref = "artifact:app/-bad.apk" }"#,
        r#"artifact = { kind = "apk", verb = "run", ref = "app.apk" }"#,
        r#"artifact = { kind = "ipa", verb = "build", ref = "app.ipa" }"#,
        r#"artifact = { kind = "apk", verb = "build", ref = "app.apk" }
app_id = "nodot""#,
        r#"artifact = { kind = "apk", verb = "build", ref = "app.apk" }
app_id = "com.example.app"
activity = "MainActivity""#,
        r#"artifact = { kind = "apk", verb = "build", ref = "app.apk" }
app_id = "com.example.app"
activity = "com.other/.MainActivity""#,
    ] {
        let code = err_code(&format!(
            "[targets.app.device]\n{}{}",
            bad,
            if bad.contains("app_id =") {
                ""
            } else {
                "\napp_id = \"com.example.app\""
            }
        ));
        assert_eq!(code, "POLYORCH_CONFIG_INVALID_VALUE", "{bad}");
    }
}

#[test]
fn device_binding_activity_and_kind_provider_compatibility() {
    assert_eq!(
        err_code(
            r#"
[devices.iphone_sim]
provider = "ios"
kind = "simulator"
selector = { udid = "11111111-1111-1111-1111-111111111119" }

[targets.app.device]
device = "iphone_sim"
artifact = { kind = "apk", verb = "build", ref = "app-debug.apk" }
app_id = "com.example.app"
"#
        ),
        "POLYORCH_CONFIG_INVALID_VALUE"
    );
    assert_eq!(
        err_code(
            r#"
[devices.iphone_sim]
provider = "ios"
kind = "simulator"
selector = { udid = "11111111-1111-1111-1111-111111111119" }

[targets.app.device]
device = "iphone_sim"
artifact = { kind = "app", verb = "build", ref = "MyApp.app" }
app_id = "com.example.app"
activity = ".MainActivity"
"#
        ),
        "POLYORCH_CONFIG_INVALID_VALUE"
    );
    parse(
        r#"
[devices.iphone_sim]
provider = "ios"
kind = "simulator"
selector = { udid = "11111111-1111-1111-1111-111111111119" }

[targets.app.device]
device = "iphone_sim"
artifact = { kind = "app", verb = "pack", ref = "MyApp.app" }
app_id = "com.example.app"
"#,
    )
    .unwrap();
}
