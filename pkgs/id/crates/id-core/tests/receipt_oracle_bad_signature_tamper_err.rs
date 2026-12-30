//! Existence receipt oracle: post-sign body tampering fails verification.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{AckContext, AckError, Responder, verify};

#[test]
fn mutating_scope_or_epoch_invalidates_signature() {
    let key = SigningKey::from_bytes(&[16_u8; 32]);
    let responder = Responder::new("node-zeta", key, [1_u8; 32]);
    let ctx = AckContext {
        receipt_id: [2_u8; 32],
        recipient_key: [3_u8; 32],
        observed_at: 100,
        epoch: 4,
        valid_from: 100,
        valid_until: 200,
    };

    let ack = responder
        .answer_challenge(b"immutable", [5_u8; 32], "tenant:orig", ctx)
        .expect("sign ack");

    let mut wrong_scope = ack.clone();
    wrong_scope.body.scope = "tenant:other".to_owned();
    assert_eq!(verify(&wrong_scope, 150), Err(AckError::BadSignature));

    let mut wrong_epoch = ack;
    wrong_epoch.body.epoch = 5;
    assert_eq!(verify(&wrong_epoch, 150), Err(AckError::BadSignature));
}
