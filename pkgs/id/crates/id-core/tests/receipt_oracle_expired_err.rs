//! Existence receipt oracle: Expired upper time boundary.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{AckContext, AckError, Responder, verify};

#[test]
fn verify_accepts_at_valid_until_and_refuses_after() {
    let key = SigningKey::from_bytes(&[15_u8; 32]);
    let responder = Responder::new("node-eps", key, [1_u8; 32]);
    let ctx = AckContext {
        receipt_id: [2_u8; 32],
        recipient_key: [3_u8; 32],
        observed_at: 500,
        epoch: 2,
        valid_from: 500,
        valid_until: 600,
    };

    let ack = responder
        .answer_challenge(b"content", [4_u8; 32], "scope:d", ctx)
        .expect("sign ack");

    assert!(verify(&ack, 600).is_ok());
    assert_eq!(verify(&ack, 601), Err(AckError::Expired));
}
