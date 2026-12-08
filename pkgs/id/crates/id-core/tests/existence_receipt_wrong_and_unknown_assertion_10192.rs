#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{
    AckContext, AckError, RECEIPT_DOMAIN, Responder, SignedAck, TAG_ACCEPTED, TAG_RETAINED_UNTIL,
};

#[test]
fn rejects_other_b19_kinds_as_wrong_assertion_and_others_as_unknown() {
    let responder = Responder::new("r2", SigningKey::from_bytes(&[0x51; 32]), [0xcc; 32]);
    let ctx = AckContext {
        receipt_id: [4; 32],
        recipient_key: [5; 32],
        observed_at: 100,
        epoch: 1,
        valid_from: 100,
        valid_until: 200,
    };
    let wire = responder
        .answer_challenge(b"data", [6; 32], "scope:two", ctx)
        .unwrap()
        .encode();
    let tag_offset = RECEIPT_DOMAIN.len() + 32;

    let mut accepted = wire.clone();
    accepted[tag_offset] = TAG_ACCEPTED;
    assert_eq!(
        SignedAck::decode(&accepted).unwrap_err(),
        AckError::WrongAssertion(TAG_ACCEPTED)
    );

    let mut retained = wire.clone();
    retained[tag_offset] = TAG_RETAINED_UNTIL;
    assert_eq!(
        SignedAck::decode(&retained).unwrap_err(),
        AckError::WrongAssertion(TAG_RETAINED_UNTIL)
    );

    let mut unknown = wire;
    unknown[tag_offset] = 99;
    assert_eq!(
        SignedAck::decode(&unknown).unwrap_err(),
        AckError::UnknownAssertion(99)
    );
}
