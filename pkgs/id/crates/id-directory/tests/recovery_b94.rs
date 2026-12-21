#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_directory::keyset::{KeysetEntry, KeysetRecord, Log, fold};
use id_directory::recovery::{
    AnnexEntry, AnnexRecord, CANCELLED_BY_SURVIVING_KEY, RECOVERY_DELAY_SECONDS, notify_targets,
};

fn hex_key(key: &SigningKey) -> String {
    key.verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn annex_record_sign_verify_and_tamper_detection() {
    let succ_admin = SigningKey::from_bytes(&[30; 32]);
    let succ_dev = SigningKey::from_bytes(&[31; 32]);
    let prev = "a".repeat(64);
    let entry = AnnexEntry::RecoveryRequest {
        identity_id: "b".repeat(64),
        keyset_head_hash: prev.clone(),
        successor_admin_key: hex_key(&succ_admin),
        successor_device_key: hex_key(&succ_dev),
        created_at: 1_700_000_000,
        reason: "lost device".to_owned(),
    };
    let mut rec = AnnexRecord::sign(&succ_admin, prev, entry).unwrap();
    assert!(rec.verify().is_ok());
    assert_eq!(rec.request_id(), Some(rec.hash.as_str()));

    rec.signature = "0".repeat(128);
    assert!(rec.verify().is_err());
}

#[test]
fn cancellation_entry_carries_request_id_and_basis() {
    let survivor = SigningKey::from_bytes(&[32; 32]);
    let req_hash = "e".repeat(64);
    let entry = AnnexEntry::RecoveryCancellation {
        identity_id: "b".repeat(64),
        request_id: req_hash.clone(),
        basis: CANCELLED_BY_SURVIVING_KEY.to_owned(),
    };
    let rec = AnnexRecord::sign(&survivor, "a".repeat(64), entry).unwrap();
    assert!(rec.verify().is_ok());
    assert_eq!(rec.request_id(), None);
    assert!(matches!(
        &rec.entry,
        AnnexEntry::RecoveryCancellation { request_id, basis, .. }
            if request_id == &req_hash && basis == CANCELLED_BY_SURVIVING_KEY
    ));
    assert_eq!(RECOVERY_DELAY_SECONDS, 259_200);
}

#[test]
fn notify_targets_includes_active_devices_and_admin_keys() {
    let admin = SigningKey::from_bytes(&[33; 32]);
    let device = SigningKey::from_bytes(&[34; 32]);
    let generation = KeysetRecord::sign(
        &admin,
        1,
        "",
        KeysetEntry::Genesis {
            admin_key: hex_key(&admin),
            device_key: hex_key(&device),
            label: "primary".to_owned(),
        },
        None,
    )
    .unwrap();
    let generation_hash = generation.hash.clone();
    let mut log = Log::default();
    log.insert(generation).unwrap();
    let head = fold(&log, &generation_hash).unwrap();
    let targets = notify_targets(&head);
    assert!(!targets.is_empty());
}
