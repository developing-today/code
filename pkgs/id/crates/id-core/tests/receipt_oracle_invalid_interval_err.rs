//! Existence receipt oracle: inverted validity interval refusal.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{AckContext, AckError, Responder, verify};

#[test]
fn inverted_validity_interval_is_refused_at_issue_and_verify() {
    let key = SigningKey::from_bytes(&[13_u8; 32]);
    let responder = Responder::new("node-gamma", key, [5_u8; 32]);
    let bad_ctx = AckContext {
        receipt_id: [6_u8; 32],
        recipient_key: [7_u8; 32],
        observed_at: 200,
        epoch: 1,
        valid_from: 300,
        valid_until: 200,
    };

    let err = responder
        .answer_challenge(b"payload", [8_u8; 32], "scope:b", bad_ctx)
        .expect_err("inverted interval must fail");
    assert_eq!(err, AckError::InvalidInterval);

    let ok_ctx = AckContext {
        valid_from: 100,
        valid_until: 200,
        ..bad_ctx
    };
    let mut ack = responder
        .answer_challenge(b"payload", [8_u8; 32], "scope:b", ok_ctx)
        .expect("valid interval");
    ack.body.valid_from = 250;
    assert_eq!(verify(&ack, 200), Err(AckError::InvalidInterval));
}
