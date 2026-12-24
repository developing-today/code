#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::recovery::{
    AnnexEntry, AnnexRecord, CANCELLED_BY_GUARDIAN_PROCESS, CANCELLED_BY_SURVIVING_KEY,
    RECOVERY_DELAY_SECONDS,
};

#[test]
fn recovery_constants_match_protocol_spec() {
    assert_eq!(RECOVERY_DELAY_SECONDS, 259_200);
    assert_eq!(CANCELLED_BY_SURVIVING_KEY, "cancelled-by-surviving-key");
    assert_eq!(
        CANCELLED_BY_GUARDIAN_PROCESS,
        "cancelled-by-guardian-process"
    );
}

#[test]
fn recovery_request_annex_record_signs_and_verifies() {
    let identity_key = SigningKey::from_bytes(&[71u8; 32]);
    let successor_key = SigningKey::from_bytes(&[72u8; 32]);
    let identity_id = hex_encode(&identity_key.verifying_key().to_bytes());
    let successor_hex = hex_encode(&successor_key.verifying_key().to_bytes());

    let entry = AnnexEntry::RecoveryRequest {
        identity_id: identity_id.clone(),
        keyset_head_hash: "a".repeat(64),
        successor_admin_key: successor_hex.clone(),
        successor_device_key: successor_hex,
        created_at: 10_000,
        reason: "lost primary laptop".to_owned(),
    };
    // prev_hash must be the keyset head the request pins (recovery.rs
    // validate_annex: keyset_head_hash == prev_hash, empty not allowed).
    let rec =
        AnnexRecord::sign(&successor_key, "a".repeat(64), entry).expect("sign recovery request");
    assert!(rec.verify().is_ok());
    assert_eq!(rec.identity_id(), identity_id);
    assert_eq!(rec.request_id(), Some(rec.hash.as_str()));
}

#[test]
fn tampered_recovery_annex_record_fails_verification() {
    let identity_key = SigningKey::from_bytes(&[73u8; 32]);
    let successor_key = SigningKey::from_bytes(&[74u8; 32]);
    let identity_id = hex_encode(&identity_key.verifying_key().to_bytes());
    let successor_hex = hex_encode(&successor_key.verifying_key().to_bytes());

    let entry = AnnexEntry::RecoveryRequest {
        identity_id,
        keyset_head_hash: "b".repeat(64),
        successor_admin_key: successor_hex.clone(),
        successor_device_key: successor_hex,
        created_at: 20_000,
        reason: "device damaged".to_owned(),
    };
    let mut rec = AnnexRecord::sign(&successor_key, "b".repeat(64), entry).expect("sign");
    rec.hash = "0".repeat(64);
    assert!(rec.verify().is_err());
}
