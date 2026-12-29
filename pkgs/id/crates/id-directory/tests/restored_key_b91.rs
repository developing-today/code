#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_directory::restored_key::{
    CLIENT_RESTORED_KEY_FILE, RESTORED_KEY_FILE, RestoreStatus, mark_restored, restored_key,
    rotation_pending, settle, warning,
};
use tempfile::tempdir;

#[test]
fn missing_marker_reports_not_restored() {
    let dir = tempdir().expect("tempdir");
    let marker = dir.path().join(RESTORED_KEY_FILE);
    assert_eq!(restored_key(&marker).expect("read missing"), None);
    assert_eq!(
        settle(&marker, None).expect("settle"),
        RestoreStatus::NotRestored
    );
    assert_ne!(RESTORED_KEY_FILE, CLIENT_RESTORED_KEY_FILE);
}

#[test]
fn mark_restored_writes_marker_and_remains_pending_without_keyset() {
    let dir = tempdir().expect("tempdir");
    let marker = dir.path().join(RESTORED_KEY_FILE);
    let pk = "aa".repeat(32);

    mark_restored(&marker, &pk).expect("mark restored");
    assert_eq!(restored_key(&marker).expect("read"), Some(pk.clone()));
    assert!(rotation_pending(None, &pk));
    assert_eq!(
        settle(&marker, None).expect("settle"),
        RestoreStatus::RotationPending(pk)
    );
}

#[test]
fn warning_message_includes_public_key_and_rotation_command() {
    let pk = "bb".repeat(32);
    let msg = warning(&pk);
    assert!(msg.contains(&pk));
    assert!(msg.contains("id keyset rotate"));
}
