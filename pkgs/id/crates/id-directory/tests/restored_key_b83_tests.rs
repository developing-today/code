#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_directory::restored_key::{
    CLIENT_RESTORED_KEY_FILE, RESTORED_KEY_FILE, RestoreStatus, mark_restored, pending,
    restored_key, rotation_pending, settle, warning,
};
use tempfile::tempdir;

#[test]
fn restored_key_mark_read_and_settle_without_keyset_stays_pending() {
    let dir = tempdir().expect("tempdir");
    let marker = dir.path().join(RESTORED_KEY_FILE);
    let pub_hex = "a".repeat(64);

    assert_eq!(restored_key(&marker).expect("missing marker"), None);
    assert_eq!(
        settle(&marker, None).expect("settle none"),
        RestoreStatus::NotRestored
    );

    mark_restored(&marker, &pub_hex).expect("write restore marker");
    assert_eq!(
        restored_key(&marker).expect("read restore marker"),
        Some(pub_hex.clone())
    );
    assert!(rotation_pending(None, &pub_hex));
    assert_eq!(
        settle(&marker, None).expect("settle pending"),
        RestoreStatus::RotationPending(pub_hex)
    );
}

#[test]
fn restored_key_pending_helper_reads_marker_with_missing_keyset() {
    let dir = tempdir().expect("tempdir");
    let marker = dir.path().join(CLIENT_RESTORED_KEY_FILE);
    let keyset_path = dir.path().join(".id-keyset.jsonl");
    let pub_hex = "b".repeat(64);

    mark_restored(&marker, &pub_hex).expect("mark restored");
    assert_eq!(
        pending(&marker, &keyset_path).expect("pending lookup"),
        Some(pub_hex)
    );
}

#[test]
fn restored_key_warning_mentions_public_key_and_rotate_command() {
    let pub_hex = "c".repeat(64);
    let msg = warning(&pub_hex);
    assert!(msg.contains(&pub_hex));
    assert!(msg.contains("id keyset rotate"));
}
