#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_directory::keyset::{KeysetEntry, KeysetRecord};
use id_directory::recovery::{AnnexEntry, AnnexRecord};
use id_directory::recovery_relay::{RecoveryRelay, RelayedRecord};
use tempfile::tempdir;

fn hex_key(key: &SigningKey) -> String {
    key.verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn relay_records_first_seen_idempotently_and_persists_across_reopen() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("relay.jsonl");
    let admin = SigningKey::from_bytes(&[60; 32]);
    let dev = SigningKey::from_bytes(&[61; 32]);
    let key_gen = KeysetRecord::sign(
        &admin,
        1,
        "",
        KeysetEntry::Genesis {
            admin_key: hex_key(&admin),
            device_key: hex_key(&dev),
            label: "box".to_owned(),
        },
        None,
    )
    .unwrap();
    let hash = key_gen.hash.clone();

    let mut relay = RecoveryRelay::open(&path).unwrap();
    let r1 = relay
        .relay(RelayedRecord::Keyset(key_gen.clone()), 500)
        .unwrap();
    assert!(r1.new);
    assert_eq!(r1.first_seen, 500);

    let r2 = relay.relay(RelayedRecord::Keyset(key_gen), 900).unwrap();
    assert!(!r2.new);
    assert_eq!(r2.first_seen, 500);

    let reopened = RecoveryRelay::open(&path).unwrap();
    assert_eq!(reopened.first_seen(&hash), Some(500));
    assert_eq!(reopened.keyset_records().count(), 1);
}

#[test]
fn relay_indexes_annex_records_by_identity() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("relay-annex.jsonl");
    let succ_admin = SigningKey::from_bytes(&[62; 32]);
    let succ_dev = SigningKey::from_bytes(&[63; 32]);
    let id = "a".repeat(64);
    let rec = AnnexRecord::sign(
        &succ_admin,
        "b".repeat(64),
        AnnexEntry::RecoveryRequest {
            identity_id: id.clone(),
            keyset_head_hash: "b".repeat(64),
            successor_admin_key: hex_key(&succ_admin),
            successor_device_key: hex_key(&succ_dev),
            created_at: 100,
            reason: "test".to_owned(),
        },
    )
    .unwrap();
    let hash = rec.hash.clone();

    let mut relay = RecoveryRelay::open(&path).unwrap();
    relay.relay(RelayedRecord::Annex(rec), 120).unwrap();
    assert_eq!(relay.annex(&id).len(), 1);
    assert!(relay.annex_record(&hash).is_some());
    assert!(relay.annex(&"c".repeat(64)).is_empty());
}

#[test]
fn relay_rejects_forged_signature() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("relay-bad.jsonl");
    let succ_admin = SigningKey::from_bytes(&[64; 32]);
    let succ_dev = SigningKey::from_bytes(&[65; 32]);
    let mut rec = AnnexRecord::sign(
        &succ_admin,
        "b".repeat(64),
        AnnexEntry::RecoveryRequest {
            identity_id: "a".repeat(64),
            keyset_head_hash: "b".repeat(64),
            successor_admin_key: hex_key(&succ_admin),
            successor_device_key: hex_key(&succ_dev),
            created_at: 100,
            reason: "forged".to_owned(),
        },
    )
    .unwrap();
    rec.signature = "0".repeat(128);

    let mut relay = RecoveryRelay::open(&path).unwrap();
    assert!(relay.relay(RelayedRecord::Annex(rec), 120).is_err());
}

#[test]
fn annex_retry_after_reopen_preserves_first_seen_floor_without_appending() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("annex-retry.jsonl");
    let admin = SigningKey::from_bytes(&[66; 32]);
    let device = SigningKey::from_bytes(&[67; 32]);
    let identity = "a".repeat(64);
    let head = "b".repeat(64);
    let request = AnnexRecord::sign(
        &admin,
        head.clone(),
        AnnexEntry::RecoveryRequest {
            identity_id: identity.clone(),
            keyset_head_hash: head,
            successor_admin_key: hex_key(&admin),
            successor_device_key: hex_key(&device),
            created_at: 150,
            reason: "clock skew fixture".to_owned(),
        },
    )
    .unwrap();
    let hash = request.hash.clone();

    let mut relay = RecoveryRelay::open(&path).unwrap();
    let initial = relay
        .relay(RelayedRecord::Annex(request.clone()), 100)
        .unwrap();
    assert!(initial.new);
    assert_eq!(initial.first_seen, 150);
    let persisted = std::fs::read(&path).unwrap();
    drop(relay);

    let mut reopened = RecoveryRelay::open(&path).unwrap();
    let retry = reopened.relay(RelayedRecord::Annex(request), 300).unwrap();
    assert!(!retry.new);
    assert_eq!(retry.first_seen, 150);
    assert_eq!(reopened.first_seen(&hash), Some(150));
    assert_eq!(reopened.annex(&identity).len(), 1);
    assert_eq!(std::fs::read(&path).unwrap(), persisted);
}
