//! Existence receipt oracle: trailing and truncated wire bytes refusal.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{AckContext, AckError, Responder, SignedAck};

#[test]
fn decode_refuses_trailing_and_truncated_wire_bytes() {
    let key = SigningKey::from_bytes(&[19_u8; 32]);
    let responder = Responder::new("node-iota", key, [2_u8; 32]);
    let ctx = AckContext {
        receipt_id: [3_u8; 32],
        recipient_key: [4_u8; 32],
        observed_at: 10,
        epoch: 1,
        valid_from: 10,
        valid_until: 20,
    };
    let wire = responder
        .answer_challenge(b"data", [5_u8; 32], "scope:g", ctx)
        .expect("sign ack")
        .encode();

    let mut with_trailing = wire.clone();
    with_trailing.push(0x00);
    assert_eq!(SignedAck::decode(&with_trailing), Err(AckError::Malformed));

    let truncated = &wire[..wire.len() - 1];
    assert_eq!(SignedAck::decode(truncated), Err(AckError::Malformed));
}
