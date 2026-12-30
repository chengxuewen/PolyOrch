use polyorch_core::device_artifact::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "polyorch-art-test-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn kind_mapping_and_classification() {
    assert_eq!(binding_kind_to_artifact_kind("apk"), Some("android-apk"));
    assert_eq!(binding_kind_to_artifact_kind("app"), Some("ios-app"));
    assert_eq!(binding_kind_to_artifact_kind("ipa"), None);
    assert_eq!(classify_output_kind("build/My.app", true), "ios-app");
    assert_eq!(classify_output_kind("build/out", true), "directory");
    assert_eq!(classify_output_kind("app-debug.apk", false), "android-apk");
    assert_eq!(classify_output_kind("x.txt", false), "file");
}

#[test]
fn app_bundle_validation_accepts_and_rejects() {
    let root = temp_dir("bundle");
    let app = root.join("My.app");
    std::fs::create_dir_all(app.join("Frameworks")).unwrap();
    std::fs::write(app.join("Info.plist"), b"plist").unwrap();
    std::fs::write(app.join("Frameworks").join("lib.dylib"), b"lib").unwrap();
    let digest = validate_app_bundle(&app).unwrap();
    assert!(digest.starts_with("sha256:"));

    let bad = root.join("Bad.app");
    std::fs::create_dir_all(&bad).unwrap();
    std::os::unix::fs::symlink("/etc/passwd", bad.join("escape")).unwrap();
    assert!(validate_app_bundle(&bad).is_err());

    let special = root.join("Special.app");
    std::fs::create_dir_all(&special).unwrap();
    let fifo = special.join("fifo");
    let cpath = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    unsafe {
        libc::mkfifo(cpath.as_ptr(), 0o600);
    }
    assert!(validate_app_bundle(&special).is_err());
}

#[test]
fn artifact_ref_resolution_and_mismatch() {
    let apk = DeviceArtifactRecord {
        id: "artifact:app/app-debug.apk".into(),
        kind: "android-apk".into(),
        locator: "app/build/app-debug.apk".into(),
        digest: Some("sha256:abc".into()),
        is_dir: false,
    };
    let app = DeviceArtifactRecord {
        id: "artifact:ios_app/MyApp.app".into(),
        kind: "ios-app".into(),
        locator: "ios/build/MyApp.app".into(),
        digest: Some("sha256:def".into()),
        is_dir: true,
    };
    let resolved =
        resolve_device_artifact("app", "artifact:app/app-debug.apk", "apk", &[apk.clone()])
            .unwrap();
    assert_eq!(resolved.id, apk.id);
    let bare = resolve_device_artifact("app", "app-debug.apk", "apk", &[apk.clone()]).unwrap();
    assert_eq!(bare.kind, "android-apk");
    assert_eq!(
        resolve_device_artifact("app", "missing.apk", "apk", &[apk.clone()])
            .unwrap_err()
            .code(),
        "POLYORCH_DEVICE_ARTIFACT_NOT_FOUND"
    );
    assert_eq!(
        resolve_device_artifact("ios_app", "MyApp.app", "app", &[app.clone()])
            .unwrap()
            .kind,
        "ios-app"
    );
    assert_eq!(
        resolve_device_artifact("app", "app-debug.apk", "app", &[apk.clone()])
            .unwrap_err()
            .code(),
        "POLYORCH_DEVICE_ARTIFACT_MISMATCH"
    );
    let dup = DeviceArtifactRecord {
        id: "app-debug.apk".into(),
        ..apk.clone()
    };
    assert_eq!(
        resolve_device_artifact("app", "app-debug.apk", "apk", &[apk, dup])
            .unwrap_err()
            .code(),
        "POLYORCH_DEVICE_ARTIFACT_AMBIGUOUS"
    );
}
