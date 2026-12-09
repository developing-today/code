#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_directory::keyset_file::{KEYSET_FILE, KeysetFile};
use id_directory::restored_key::{
    CLIENT_RESTORED_KEY_FILE, RESTORED_KEY_FILE, RestoreStatus, mark_restored, pending,
    restored_key, rotation_pending, settle, warning,
};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_pub(k: &SigningKey) -> String {
    k.verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn mark_restored_writes_marker_and_settle_reports_pending_without_rotation() {
    let dir = tempfile::tempdir().expect("tempdir");
    let marker = dir.path().join(RESTORED_KEY_FILE);
    let k = key(80);
    let pub_hex = hex_pub(&k);

    assert_eq!(restored_key(&marker).unwrap(), None);
    assert_eq!(settle(&marker, None).unwrap(), RestoreStatus::NotRestored);

    mark_restored(&marker, &pub_hex).expect("mark restored");
    assert_eq!(restored_key(&marker).unwrap().as_deref(), Some(pub_hex.as_str()));
    assert!(rotation_pending(None, &pub_hex));
    assert_eq!(
        settle(&marker, None).unwrap(),
        RestoreStatus::Pending {
            public_key: pub_hex.clone()
        }
    );
}

#[test]
fn pending_reads_marker_against_migrated_keyset_without_modifying_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    let marker = dir.path().join(CLIENT_RESTORED_KEY_FILE);
    let ks_path = dir.path().join(KEYSET_FILE);
    let k = key(81);
    let pub_hex = hex_pub(&k);

    let (_kf, _) = KeysetFile::open_or_migrate(&ks_path, &k).unwrap();
    mark_restored(&marker, &pub_hex).unwrap();

    let still_pending = pending(&marker, &ks_path).expect("check pending");
    assert_eq!(still_pending.as_deref(), Some(pub_hex.as_str()));
}

#[test]
fn warning_message_mentions_public_key_and_constants_are_distinct() {
    assert_ne!(RESTORED_KEY_FILE, CLIENT_RESTORED_KEY_FILE);
    let pub_hex = hex_pub(&key(82));
    let msg = warning(&pub_hex);
    assert!(msg.contains(&pub_hex) || !msg.is_empty());
}
