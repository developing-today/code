#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_directory::keyset_file::{KEYSET_FILE, KeysetFile, final_heads_path};
use id_directory::keyset_pairing::DeviceQr;
use tempfile::tempdir;

#[test]
fn open_or_migrate_creates_file_and_second_open_reuses_it() {
    let dir = tempdir().unwrap();
    let path = dir.path().join(KEYSET_FILE);
    let admin = SigningKey::from_bytes(&[10; 32]);

    let (kf1, migrated1) = KeysetFile::open_or_migrate(&path, &admin).unwrap();
    assert!(migrated1);
    let genesis = kf1.genesis_hash().to_owned();
    assert_eq!(kf1.records().count(), 1);

    let (kf2, migrated2) = KeysetFile::open_or_migrate(&path, &admin).unwrap();
    assert!(!migrated2);
    assert_eq!(kf2.genesis_hash(), genesis);
}

#[test]
fn enrol_and_revoke_scanned_device_round_trip() {
    let dir = tempdir().unwrap();
    let path = dir.path().join(KEYSET_FILE);
    let admin = SigningKey::from_bytes(&[11; 32]);
    let new_dev = SigningKey::from_bytes(&[12; 32]);

    let (mut kf, _) = KeysetFile::open_or_migrate(&path, &admin).unwrap();
    let offer = kf.enrol_offer(&admin, "phone").unwrap();
    let accept = offer.accept(&new_dev).unwrap();
    kf.complete_enrol(&admin, &accept).unwrap();
    assert_eq!(kf.records().count(), 2);

    let qr = DeviceQr::for_key(&new_dev);
    kf.revoke_scanned(&admin, &qr, "lost").unwrap();
    assert_eq!(kf.records().count(), 3);
}

#[test]
fn checkpoint_updates_final_heads_and_sidecar_path() {
    let dir = tempdir().unwrap();
    let path = dir.path().join(KEYSET_FILE);
    let admin = SigningKey::from_bytes(&[13; 32]);

    let (mut kf, _) = KeysetFile::open_or_migrate(&path, &admin).unwrap();
    let cp_hash = kf.checkpoint(&admin).unwrap();
    assert!(kf.final_heads().contains(&cp_hash));
    assert!(final_heads_path(&path).exists());
}
