//! Existence receipt oracle: `check_presence` mismatch refusal.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{AckContext, AckError, Responder, check_presence};

#[test]
fn check_presence_rejects_different_content_bytes() {
    let key = SigningKey::from_bytes(&[12_u8; 32]);
    let responder = Responder::new("node-beta", key, [1_u8; 32]);
    let ctx = AckContext {
        receipt_id: [2_u8; 32],
        recipient_key: [3_u8; 32],
        observed_at: 10,
        epoch: 1,
        valid_from: 10,
        valid_until: 50,
    };

    let signed = responder
        .answer_challenge(b"original-bytes", [4_u8; 32], "scope:a", ctx)
        .expect("sign ack");

    let err = check_presence(&signed.body, b"tampered-bytes")
        .expect_err("wrong content must fail presence check");
    assert_eq!(err, AckError::PresenceMismatch);
}
