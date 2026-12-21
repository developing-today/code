#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset::KeysetEntry;
use id_directory::keyset_file::{KeysetFile, MIGRATED_DEVICE_LABEL, final_heads_path};
use tempfile::tempdir;

#[test]
fn open_or_migrate_creates_genesis_and_reopens_cleanly() {
    let dir = tempdir().unwrap();
    let path = dir.path().join(".id-keyset.jsonl");
    let key = SigningKey::from_bytes(&[20u8; 32]);
    let pk = hex_encode(&key.verifying_key().to_bytes());

    let (kf, migrated) = KeysetFile::open_or_migrate(&path, &key).unwrap();
    assert!(migrated);
    let state = kf.state().unwrap();
    assert!(state.is_admin(&pk));
    assert!(state.is_device(&pk));
    assert_eq!(state.devices.get(&pk).unwrap().label, MIGRATED_DEVICE_LABEL);

    let (kf2, migrated2) = KeysetFile::open_or_migrate(&path, &key).unwrap();
    assert!(!migrated2);
    assert_eq!(kf2.genesis_hash(), kf.genesis_hash());

    let opened = KeysetFile::open_existing(&path, &state.identity_id).unwrap();
    assert!(opened.is_some());
    assert!(final_heads_path(&path).to_string_lossy().contains("final"));
}

#[test]
fn open_existing_returns_none_for_missing_file_and_append_persists() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("missing.jsonl");
    assert!(
        KeysetFile::open_existing(&path, &"a".repeat(64))
            .unwrap()
            .is_none()
    );

    let key = SigningKey::from_bytes(&[21u8; 32]);
    let (mut kf, _) = KeysetFile::open_or_migrate(&path, &key).unwrap();
    kf.append(
        &key,
        KeysetEntry::IdpBindingBound {
            binding_id: "idp:alice".to_owned(),
        },
        None,
    )
    .unwrap();
    assert_eq!(kf.records().count(), 2);
}
