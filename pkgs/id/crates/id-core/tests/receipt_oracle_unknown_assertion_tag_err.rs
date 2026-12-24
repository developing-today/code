//! Existence receipt oracle: unknown B19 assertion tag refusal.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{AckContext, AckError, RECEIPT_DOMAIN, Responder, SignedAck};

#[test]
fn decode_refuses_unknown_assertion_tag() {
    let key = SigningKey::from_bytes(&[18_u8; 32]);
    let responder = Responder::new("node-theta", key, [2_u8; 32]);
    let ctx = AckContext {
        receipt_id: [3_u8; 32],
        recipient_key: [4_u8; 32],
        observed_at: 10,
        epoch: 1,
        valid_from: 10,
        valid_until: 20,
    };
    let mut wire = responder
        .answer_challenge(b"data", [5_u8; 32], "scope:f", ctx)
        .expect("sign ack")
        .encode();

    let tag_offset = RECEIPT_DOMAIN.len() + 32;
    wire[tag_offset] = 99;
    assert_eq!(
        SignedAck::decode(&wire),
        Err(AckError::UnknownAssertion(99))
    );
}
