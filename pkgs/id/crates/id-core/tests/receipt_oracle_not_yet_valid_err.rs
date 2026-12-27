//! Existence receipt oracle: `NotYetValid` lower time boundary.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{AckContext, AckError, Responder, verify};

#[test]
fn verify_refuses_before_valid_from_and_accepts_at_boundary() {
    let key = SigningKey::from_bytes(&[14_u8; 32]);
    let responder = Responder::new("node-delta", key, [9_u8; 32]);
    let ctx = AckContext {
        receipt_id: [10_u8; 32],
        recipient_key: [11_u8; 32],
        observed_at: 500,
        epoch: 2,
        valid_from: 500,
        valid_until: 600,
    };

    let ack = responder
        .answer_challenge(b"content", [12_u8; 32], "scope:c", ctx)
        .expect("sign ack");

    assert_eq!(verify(&ack, 499), Err(AckError::NotYetValid));
    assert!(verify(&ack, 500).is_ok());
}
