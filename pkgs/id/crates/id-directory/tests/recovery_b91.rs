#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::recovery::{
    AnnexEntry, AnnexRecord, CANCELLED_BY_GUARDIAN_PROCESS, CANCELLED_BY_SURVIVING_KEY,
    RECOVERY_DELAY_SECONDS,
};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_pub(k: &SigningKey) -> String {
    hex_encode(&k.verifying_key().to_bytes())
}

#[test]
fn recovery_constants_match_protocol_values() {
    assert_eq!(RECOVERY_DELAY_SECONDS, 259_200);
    assert_eq!(CANCELLED_BY_SURVIVING_KEY, "cancelled-by-surviving-key");
    assert_eq!(
        CANCELLED_BY_GUARDIAN_PROCESS,
        "cancelled-by-guardian-process"
    );
}

#[test]
fn recovery_request_annex_record_signs_verifies_and_reports_identity() {
    let succ_admin = key(52);
    let succ_dev = key(53);
    let head = "11".repeat(32);
    let identity = hex_pub(&key(50));

    let entry = AnnexEntry::RecoveryRequest {
        identity_id: identity.clone(),
        keyset_head_hash: head.clone(),
        successor_admin_key: hex_pub(&succ_admin),
        successor_device_key: hex_pub(&succ_dev),
        created_at: 1_700_000_000,
        reason: "lost hardware token".to_owned(),
    };
    // validate_annex: a recovery request must be signed by its successor
    // admin key (recovery.rs), so the signer is succ_admin, not a third key.
    let rec = AnnexRecord::sign(&succ_admin, &head, entry).expect("sign request");
    assert!(rec.verify().is_ok());
    assert_eq!(rec.identity_id(), identity);
    assert_eq!(rec.request_id(), Some(rec.hash.as_str()));
}

#[test]
fn recovery_approval_and_cancellation_verify_and_detect_tampering() {
    let guardian = key(54);
    let head = "22".repeat(32);
    let req_id = "33".repeat(32);
    let identity = hex_pub(&key(55));

    let approval = AnnexRecord::sign(
        &guardian,
        &head,
        AnnexEntry::RecoveryApproval {
            identity_id: identity.clone(),
            request_id: req_id.clone(),
            guardian: hex_pub(&guardian),
            approved_at: 1_700_000_100,
        },
    )
    .expect("sign approval");
    assert!(approval.verify().is_ok());
    // request_id() is Some only for a RecoveryRequest; the approval's id is
    // in its entry (see recovery_annex_b86_tests).
    assert_eq!(approval.request_id(), None);
    assert!(matches!(
        &approval.entry,
        AnnexEntry::RecoveryApproval { request_id, .. } if request_id == &req_id
    ));

    let mut cancel = AnnexRecord::sign(
        &guardian,
        &head,
        AnnexEntry::RecoveryCancellation {
            identity_id: identity,
            request_id: req_id,
            basis: CANCELLED_BY_SURVIVING_KEY.to_owned(),
        },
    )
    .expect("sign cancellation");
    assert!(cancel.verify().is_ok());

    cancel.prev_hash = "44".repeat(32);
    assert!(cancel.verify().is_err());
}
