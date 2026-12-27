#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_directory::keyset_file::{
    CLIENT_KEYSET_FILE, KEYSET_FILE, KeysetFile, MIGRATED_DEVICE_LABEL, final_heads_path,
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
fn open_or_migrate_creates_once_and_reopens_without_remigrating() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(KEYSET_FILE);
    let admin = key(40);

    let (kf1, migrated1) = KeysetFile::open_or_migrate(&path, &admin).expect("migrate");
    assert!(migrated1);
    let genesis_hash = kf1.genesis_hash().to_owned();
    assert_eq!(kf1.records().count(), 1);

    let (kf2, migrated2) = KeysetFile::open_or_migrate(&path, &admin).expect("reopen");
    assert!(!migrated2);
    assert_eq!(kf2.genesis_hash(), genesis_hash);
    assert_eq!(kf2.state().unwrap().identity_id, hex_pub(&admin));
}

#[test]
fn open_existing_returns_none_when_missing_and_loads_when_present() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(CLIENT_KEYSET_FILE);
    let admin = key(41);
    let id = hex_pub(&admin);

    assert!(KeysetFile::open_existing(&path, &id).unwrap().is_none());
    assert!(!path.exists());

    let (created, _) = KeysetFile::open_or_migrate(&path, &admin).unwrap();
    let loaded = KeysetFile::open_existing(&path, &id)
        .unwrap()
        .expect("existing keyset");
    assert_eq!(loaded.genesis_hash(), created.genesis_hash());
}

#[test]
fn final_heads_path_and_constants_are_well_formed() {
    assert_eq!(KEYSET_FILE, ".id-keyset.jsonl");
    assert_eq!(CLIENT_KEYSET_FILE, ".id-keyset-client.jsonl");
    assert_eq!(MIGRATED_DEVICE_LABEL, "original device");

    let dir = tempfile::tempdir().expect("tempdir");
    let log_path = dir.path().join(KEYSET_FILE);
    let heads = final_heads_path(&log_path);
    assert_ne!(heads, log_path);
    assert_eq!(heads.parent(), log_path.parent());
}
