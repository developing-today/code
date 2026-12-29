#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset::{KeysetEntry, KeysetRecord, Log, fold};
use id_directory::recovery::{
    AnnexEntry, AnnexRecord, CANCELLED_BY_SURVIVING_KEY, RECOVERY_DELAY_SECONDS, notify_targets,
};

fn pub_hex(k: &SigningKey) -> String {
    hex_encode(&k.verifying_key().to_bytes())
}

#[test]
fn annex_records_sign_verify_and_extract_ids() {
    assert_eq!(RECOVERY_DELAY_SECONDS, 259_200);
    let succ_admin = SigningKey::from_bytes(&[50u8; 32]);
    let succ_dev = SigningKey::from_bytes(&[51u8; 32]);
    let guardian = SigningKey::from_bytes(&[52u8; 32]);
    let identity_id = "a".repeat(64);
    let head_hash = "b".repeat(64);

    let req = AnnexRecord::sign(
        &succ_admin,
        &head_hash,
        AnnexEntry::RecoveryRequest {
            identity_id: identity_id.clone(),
            keyset_head_hash: head_hash.clone(),
            successor_admin_key: pub_hex(&succ_admin),
            successor_device_key: pub_hex(&succ_dev),
            created_at: 1_000,
            reason: "lost phone".to_owned(),
        },
    )
    .unwrap();
    req.verify().unwrap();
    assert_eq!(req.identity_id(), identity_id);
    assert_eq!(req.request_id(), Some(req.hash.as_str()));

    let appr = AnnexRecord::sign(
        &guardian,
        &head_hash,
        AnnexEntry::RecoveryApproval {
            identity_id: identity_id.clone(),
            request_id: req.hash.clone(),
            guardian: "c".repeat(64),
            approved_at: 1_100,
        },
    )
    .unwrap();
    appr.verify().unwrap();
    // AnnexRecord::request_id is Some only for a RecoveryRequest (recovery.rs:
    // "A request's content address"); an approval carries the id in its entry.
    assert_eq!(appr.request_id(), None);
    assert!(matches!(
        &appr.entry,
        AnnexEntry::RecoveryApproval { request_id, .. } if request_id == &req.hash
    ));

    let mut cancel = AnnexRecord::sign(
        &guardian,
        &head_hash,
        AnnexEntry::RecoveryCancellation {
            identity_id,
            request_id: req.hash,
            basis: CANCELLED_BY_SURVIVING_KEY.to_owned(),
        },
    )
    .unwrap();
    cancel.verify().unwrap();
    cancel.signature = "0".repeat(128);
    assert!(cancel.verify().is_err());
}

#[test]
fn notify_targets_includes_active_device_keys_and_guardians() {
    let admin = SigningKey::from_bytes(&[53u8; 32]);
    let dev = SigningKey::from_bytes(&[54u8; 32]);
    let mut log = Log::default();
    let g = KeysetRecord::sign(
        &admin,
        1,
        "",
        KeysetEntry::Genesis {
            admin_key: pub_hex(&admin),
            device_key: pub_hex(&dev),
            label: "d".to_owned(),
        },
        None,
    )
    .unwrap();
    log.insert(g.clone()).unwrap();
    let state = fold(&log, &g.hash).unwrap();
    let targets = notify_targets(&state);
    // Current contract (recovery::notify_targets, Decision 4): every
    // unrevoked device and every guardian — an admin key as such is not a
    // target (this fold names no guardians, so only the device is).
    assert!(!targets.contains(&pub_hex(&admin)));
    assert!(targets.contains(&pub_hex(&dev)));
}
