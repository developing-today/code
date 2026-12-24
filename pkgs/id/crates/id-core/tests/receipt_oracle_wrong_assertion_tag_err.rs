//! Existence receipt oracle: wrong B19 assertion tag refusal.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{
    AckContext, AckError, RECEIPT_DOMAIN, Responder, SignedAck, TAG_ACCEPTED, TAG_RETAINED_UNTIL,
};

#[test]
fn decode_refuses_accepted_and_retained_until_tags() {
    let key = SigningKey::from_bytes(&[17_u8; 32]);
    let responder = Responder::new("node-eta", key, [2_u8; 32]);
    let ctx = AckContext {
        receipt_id: [3_u8; 32],
        recipient_key: [4_u8; 32],
        observed_at: 10,
        epoch: 1,
        valid_from: 10,
        valid_until: 20,
    };
    let wire = responder
        .answer_challenge(b"data", [5_u8; 32], "scope:e", ctx)
        .expect("sign ack")
        .encode();

    let tag_offset = RECEIPT_DOMAIN.len() + 32;

    let mut accepted_wire = wire.clone();
    accepted_wire[tag_offset] = TAG_ACCEPTED;
    assert_eq!(
        SignedAck::decode(&accepted_wire),
        Err(AckError::WrongAssertion(TAG_ACCEPTED))
    );

    let mut retained_wire = wire;
    retained_wire[tag_offset] = TAG_RETAINED_UNTIL;
    assert_eq!(
        SignedAck::decode(&retained_wire),
        Err(AckError::WrongAssertion(TAG_RETAINED_UNTIL))
    );
}
