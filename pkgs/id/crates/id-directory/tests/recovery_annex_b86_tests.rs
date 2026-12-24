#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_directory::recovery::{
    AnnexEntry, AnnexRecord, CANCELLED_BY_GUARDIAN_PROCESS, CANCELLED_BY_SURVIVING_KEY,
    RECOVERY_DELAY_SECONDS,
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
fn recovery_request_and_approval_sign_and_verify() {
    let identity = hex_pub(&key(60));
    let successor_admin = key(61);
    let successor_device = key(62);
    let guardian = key(63);
    let head_hash = "11".repeat(32);

    let req = AnnexRecord::sign(
        &successor_admin,
        &head_hash,
        AnnexEntry::RecoveryRequest {
            identity_id: identity.clone(),
            keyset_head_hash: head_hash.clone(),
            successor_admin_key: hex_pub(&successor_admin),
            successor_device_key: hex_pub(&successor_device),
            created_at: 1_700_000_000,
            reason: "lost primary device".to_owned(),
        },
    )
    .expect("sign recovery request");
    assert!(req.verify().is_ok());
    assert_eq!(req.identity_id(), identity);
    assert_eq!(req.request_id(), Some(req.hash.as_str()));

    let approval = AnnexRecord::sign(
        &guardian,
        &head_hash,
        AnnexEntry::RecoveryApproval {
            identity_id: identity.clone(),
            request_id: req.hash.clone(),
            guardian: hex_pub(&guardian),
            approved_at: 1_700_000_100,
        },
    )
    .expect("sign approval");
    assert!(approval.verify().is_ok());
    // AnnexRecord::request_id is Some only for a RecoveryRequest; an
    // approval carries the id in its entry (recovery.rs).
    assert_eq!(approval.request_id(), None);
    assert!(matches!(
        &approval.entry,
        AnnexEntry::RecoveryApproval { request_id, .. } if request_id == &req.hash
    ));
}

#[test]
fn recovery_cancellation_verifies_and_constants_match() {
    assert_eq!(RECOVERY_DELAY_SECONDS, 259_200);
    assert_eq!(CANCELLED_BY_SURVIVING_KEY, "cancelled-by-surviving-key");
    assert_eq!(
        CANCELLED_BY_GUARDIAN_PROCESS,
        "cancelled-by-guardian-process"
    );

    let surviving = key(64);
    let identity = hex_pub(&surviving);
    let head_hash = "22".repeat(32);
    let req_hash = "33".repeat(32);

    let cancel = AnnexRecord::sign(
        &surviving,
        &head_hash,
        AnnexEntry::RecoveryCancellation {
            identity_id: identity.clone(),
            request_id: req_hash.clone(),
            basis: CANCELLED_BY_SURVIVING_KEY.to_owned(),
        },
    )
    .expect("sign cancellation");
    assert!(cancel.verify().is_ok());
    assert_eq!(cancel.identity_id(), identity);
    // Same request_id contract as approvals: None for a cancellation, the
    // id lives in the entry.
    assert_eq!(cancel.request_id(), None);
    assert!(matches!(
        &cancel.entry,
        AnnexEntry::RecoveryCancellation { request_id, .. } if request_id == &req_hash
    ));
}

#[test]
fn tampered_annex_record_fails_verification() {
    let successor = key(65);
    let head_hash = "44".repeat(32);
    let mut req = AnnexRecord::sign(
        &successor,
        &head_hash,
        AnnexEntry::RecoveryRequest {
            identity_id: hex_pub(&key(66)),
            keyset_head_hash: head_hash.clone(),
            successor_admin_key: hex_pub(&successor),
            successor_device_key: hex_pub(&successor),
            created_at: 1_700_000_500,
            reason: "broken hardware".to_owned(),
        },
    )
    .unwrap();
    req.prev_hash = "55".repeat(32);
    assert!(req.verify().is_err());
}
