#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset_file::{
    CLIENT_KEYSET_FILE, KEYSET_FILE, KeysetFile, MIGRATED_DEVICE_LABEL, final_heads_path,
};
use tempfile::tempdir;

#[test]
fn keyset_file_migrates_fresh_path_and_reopens_without_remigrating() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join(KEYSET_FILE);
    let key = SigningKey::from_bytes(&[51u8; 32]);

    let (kf1, migrated1) = KeysetFile::open_or_migrate(&path, &key).expect("initial migrate");
    assert!(migrated1);
    assert_eq!(kf1.records().count(), 1);
    let state1 = kf1.state().expect("fold state");

    let (kf2, migrated2) = KeysetFile::open_or_migrate(&path, &key).expect("reopen");
    assert!(!migrated2);
    assert_eq!(kf2.genesis_hash(), kf1.genesis_hash());
    assert_eq!(
        kf2.state().expect("fold state 2").identity_id,
        state1.identity_id
    );
}

#[test]
fn keyset_file_refuses_opening_under_different_identity() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join(CLIENT_KEYSET_FILE);
    let key_a = SigningKey::from_bytes(&[52u8; 32]);
    let key_b = SigningKey::from_bytes(&[53u8; 32]);

    let _ = KeysetFile::open_or_migrate(&path, &key_a).expect("create for key_a");
    assert!(KeysetFile::open_or_migrate(&path, &key_b).is_err());

    let id_b = hex_encode(&key_b.verifying_key().to_bytes());
    let existing = KeysetFile::open_existing(&path, &id_b).expect("open_existing");
    assert!(existing.is_none());
}

#[test]
fn keyset_file_constants_and_final_heads_path_are_well_formed() {
    assert_eq!(KEYSET_FILE, ".id-keyset.jsonl");
    assert_eq!(CLIENT_KEYSET_FILE, ".id-keyset-client.jsonl");
    assert_eq!(MIGRATED_DEVICE_LABEL, "original device");

    let dir = tempdir().expect("tempdir");
    let log_path = dir.path().join(KEYSET_FILE);
    let heads_path = final_heads_path(&log_path);
    assert_ne!(heads_path, log_path);
}
