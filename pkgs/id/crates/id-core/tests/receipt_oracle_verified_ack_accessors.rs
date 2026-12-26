//! Existence receipt oracle: `VerifiedAck` metadata accessors.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{ASSERTION_VERIFIED_PRESENT, AckContext, Responder, verify};

#[test]
fn verified_ack_exposes_bound_responder_scope_and_epoch() {
    let key = SigningKey::from_bytes(&[22_u8; 32]);
    let responder = Responder::new("node-mu", key, [9_u8; 32]);
    let ctx = AckContext {
        receipt_id: [8_u8; 32],
        recipient_key: [7_u8; 32],
        observed_at: 1000,
        epoch: 42,
        valid_from: 1000,
        valid_until: 2000,
    };

    let ack = responder
        .answer_challenge(b"hello", [6_u8; 32], "tenant:prod", ctx)
        .expect("sign ack");
    let verified = verify(&ack, 1500).expect("verify");

    assert_eq!(verified.assertion(), ASSERTION_VERIFIED_PRESENT);
    assert_eq!(verified.responder(), "node-mu");
    assert_eq!(verified.scope(), "tenant:prod");
    assert_eq!(verified.epoch(), 42);
}
