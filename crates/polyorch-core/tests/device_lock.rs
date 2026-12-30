use polyorch_core::device_lock::{
    acquire_device_lease_in, canonical_lock_filename, DeviceLockError,
};
use polyorch_core::device_spawn::{open_raw_log, spawn_detached};
use std::collections::BTreeMap;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let seq = SEQ.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "polyorch-device-test-{tag}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    dir
}

#[test]
fn hash_filename_and_same_identity_serializes() {
    let dir = temp_dir("lease");
    let identity = "android:emulator:../weird identity-256";
    let filename = canonical_lock_filename(identity);
    assert_eq!(filename.len(), 69);
    assert!(filename.ends_with(".lock"));
    assert!(filename[..64].bytes().all(|b| b.is_ascii_hexdigit()));

    let lease = acquire_device_lease_in(&dir, identity, Duration::from_millis(200), || false)
        .expect("first lease");
    let path = dir.join(&filename);
    assert!(path.is_file());
    let meta = std::fs::metadata(&path).unwrap();
    assert_eq!(meta.mode() & 0o777, 0o600);
    assert_eq!(meta.nlink(), 1);

    let err = acquire_device_lease_in(&dir, identity, Duration::from_millis(60), || false)
        .expect_err("second lease should time out");
    assert!(matches!(err, DeviceLockError::Timeout { .. }), "{err:?}");

    let other = acquire_device_lease_in(
        &dir,
        "ios:simulator:11111111-1111-1111-1111-111111111111",
        Duration::from_millis(200),
        || false,
    )
    .expect("distinct identity is independent");
    drop(other);

    drop(lease);
    // Never unlink lock files.
    assert!(path.is_file());
    let again = acquire_device_lease_in(&dir, identity, Duration::from_millis(200), || false)
        .expect("released lease can be reacquired");
    drop(again);
}

#[test]
fn long_and_traversal_identities_do_not_escape_or_exceed_name_max() {
    let dir = temp_dir("traversal");
    let long = format!("android:physical:{}", "a".repeat(256));
    let traversal = "../../../../etc/passwd";
    for identity in [long.as_str(), traversal] {
        let _lease =
            acquire_device_lease_in(&dir, identity, Duration::from_millis(100), || false).unwrap();
        let name = canonical_lock_filename(identity);
        assert!(!name.contains('/') && !name.contains(".."));
        assert!(dir.join(&name).is_file());
    }
}

#[test]
fn unsafe_lock_dir_rejected() {
    let dir = temp_dir("unsafe");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let err = acquire_device_lease_in(&dir, "k", Duration::from_millis(50), || false)
        .expect_err("world-readable dir must fail");
    assert!(
        matches!(err, DeviceLockError::UnsafeDirectory(_)),
        "{err:?}"
    );

    let parent = temp_dir("symlink");
    let link = parent.join("link");
    std::os::unix::fs::symlink(&dir, &link).unwrap();
    let err = acquire_device_lease_in(&link, "k", Duration::from_millis(50), || false)
        .expect_err("symlink dir must fail");
    assert!(
        matches!(err, DeviceLockError::UnsafeDirectory(_)),
        "{err:?}"
    );
}

#[test]
fn cancel_interrupts_wait() {
    let dir = temp_dir("cancel");
    let identity = "android:emulator:cancel";
    let _held =
        acquire_device_lease_in(&dir, identity, Duration::from_millis(100), || false).unwrap();
    let start = std::time::Instant::now();
    let err = acquire_device_lease_in(&dir, identity, Duration::from_secs(5), || true)
        .expect_err("cancel should stop wait");
    assert!(matches!(err, DeviceLockError::Timeout { .. }));
    assert!(start.elapsed() < Duration::from_secs(1));
}

#[test]
fn detached_spawn_sets_session_and_writes_owner_only_log() {
    let dir = temp_dir("spawn");
    let log = dir.join("logs").join("device-detached.raw.log");
    let mut env = BTreeMap::new();
    env.insert("PATH".to_string(), "/usr/bin:/bin".to_string());
    let child = spawn_detached(
        std::path::Path::new("/bin/sh"),
        &["-c".to_string(), "echo detached-ok; sleep 0.2".to_string()],
        &dir,
        &env,
        &log,
    )
    .unwrap();
    assert!(log.is_file());
    let meta = std::fs::metadata(&log).unwrap();
    assert_eq!(meta.mode() & 0o777, 0o600);
    let sid = unsafe { libc::getsid(child.pid as libc::pid_t) };
    assert_eq!(
        sid, child.pid as libc::pid_t,
        "child should lead new session"
    );
    std::thread::sleep(Duration::from_millis(120));
    let content = std::fs::read_to_string(&log).unwrap();
    assert!(content.contains("detached-ok"), "log content: {content:?}");

    let link = dir.join("raw-link.log");
    std::os::unix::fs::symlink(&log, &link).unwrap();
    assert!(
        open_raw_log(&link).is_err(),
        "symlink raw log must be rejected"
    );
}
