#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{AckContext, AckError, Responder, verify};

#[test]
fn tampering_body_signature_or_responder_key_fails_verification() {
    let responder = Responder::new("r4", SigningKey::from_bytes(&[0x71; 32]), [0xee; 32]);
    let other_key = SigningKey::from_bytes(&[0x72; 32])
        .verifying_key()
        .to_bytes();
    let ctx = AckContext {
        receipt_id: [1; 32],
        recipient_key: [2; 32],
        observed_at: 100,
        epoch: 3,
        valid_from: 100,
        valid_until: 200,
    };
    let signed = responder
        .answer_challenge(b"secret", [3; 32], "scope:a", ctx)
        .unwrap();

    let mut bad_sig = signed.clone();
    bad_sig.signature[0] ^= 0x01;
    assert_eq!(verify(&bad_sig, 150).unwrap_err(), AckError::BadSignature);

    let mut bad_scope = signed.clone();
    bad_scope.body.scope = "scope:b".to_owned();
    assert_eq!(verify(&bad_scope, 150).unwrap_err(), AckError::BadSignature);

    let mut bad_epoch = signed.clone();
    bad_epoch.body.epoch = 4;
    assert_eq!(verify(&bad_epoch, 150).unwrap_err(), AckError::BadSignature);

    let mut swapped_key = signed;
    swapped_key.body.responder_key = other_key;
    assert_eq!(
        verify(&swapped_key, 150).unwrap_err(),
        AckError::BadSignature
    );
}
