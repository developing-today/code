#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_directory::keyset::{KeysetEntry, KeysetRecord, Log, fold};
use id_directory::restored_key::{
    RESTORED_KEY_FILE, RestoreStatus, mark_restored, restored_key, rotation_pending, settle,
    warning,
};
use tempfile::tempdir;

fn hex_key(key: &SigningKey) -> String {
    key.verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn mark_restored_writes_and_reads_marker_and_absent_returns_not_restored() {
    let dir = tempdir().unwrap();
    let marker = dir.path().join(RESTORED_KEY_FILE);
    assert_eq!(restored_key(&marker).unwrap(), None);
    assert_eq!(settle(&marker, None).unwrap(), RestoreStatus::NotRestored);

    let key = SigningKey::from_bytes(&[80; 32]);
    let pk = hex_key(&key);
    mark_restored(&marker, &pk).unwrap();
    assert_eq!(restored_key(&marker).unwrap(), Some(pk.clone()));
    assert!(warning(&pk).contains(&pk[..8]));
}

#[test]
fn settle_reports_rotation_pending_while_key_is_active_admin() {
    let dir = tempdir().unwrap();
    let marker = dir.path().join(RESTORED_KEY_FILE);
    let admin = SigningKey::from_bytes(&[81; 32]);
    let dev = SigningKey::from_bytes(&[82; 32]);
    let pk = hex_key(&admin);
    mark_restored(&marker, &pk).unwrap();

    let generation = KeysetRecord::sign(
        &admin,
        1,
        "",
        KeysetEntry::Genesis {
            admin_key: pk.clone(),
            device_key: hex_key(&dev),
            label: "laptop".to_owned(),
        },
        None,
    )
    .unwrap();
    let generation_hash = generation.hash.clone();
    let mut log = Log::default();
    log.insert(generation).unwrap();
    let state = fold(&log, &generation_hash).unwrap();

    assert!(rotation_pending(Some(&state), &pk));
    assert_eq!(
        settle(&marker, Some(&state)).unwrap(),
        RestoreStatus::RotationPending(pk)
    );
}

#[test]
fn settle_retires_marker_once_admin_key_has_rotated() {
    let dir = tempdir().unwrap();
    let marker = dir.path().join(RESTORED_KEY_FILE);
    let old_admin = SigningKey::from_bytes(&[83; 32]);
    let new_admin = SigningKey::from_bytes(&[84; 32]);
    let dev = SigningKey::from_bytes(&[85; 32]);
    let old_pk = hex_key(&old_admin);
    mark_restored(&marker, &old_pk).unwrap();

    let generation = KeysetRecord::sign(
        &old_admin,
        1,
        "",
        KeysetEntry::Genesis {
            admin_key: old_pk.clone(),
            device_key: hex_key(&dev),
            label: "laptop".to_owned(),
        },
        None,
    )
    .unwrap();
    let generation_hash = generation.hash.clone();
    let rot = KeysetRecord::sign(
        &old_admin,
        2,
        generation_hash.clone(),
        KeysetEntry::AdminKeyRotated {
            new_admin_key: hex_key(&new_admin),
        },
        Some(&new_admin),
    )
    .unwrap();
    let mut log = Log::default();
    log.insert(generation).unwrap();
    log.insert(rot).unwrap();
    let state = fold(&log, &generation_hash).unwrap();

    assert!(!rotation_pending(Some(&state), &old_pk));
    assert_eq!(
        settle(&marker, Some(&state)).unwrap(),
        RestoreStatus::Retired(old_pk)
    );
    assert!(!marker.exists());
}
