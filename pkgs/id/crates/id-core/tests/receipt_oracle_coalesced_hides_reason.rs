//! Existence receipt oracle: external coalescing of `NotPresent` and Indeterminate.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{
    AckContext, CoalescedExistence, ExistenceResult, Responder, verify,
};

#[test]
fn not_present_and_indeterminate_coalesce_identically() {
    assert_ne!(ExistenceResult::NotPresent, ExistenceResult::Indeterminate);
    assert_eq!(
        ExistenceResult::NotPresent.coalesced(),
        CoalescedExistence::NotVerified
    );
    assert_eq!(
        ExistenceResult::Indeterminate.coalesced(),
        CoalescedExistence::NotVerified
    );

    let key = SigningKey::from_bytes(&[21_u8; 32]);
    let responder = Responder::new("node-lambda", key, [1_u8; 32]);
    let ctx = AckContext {
        receipt_id: [2_u8; 32],
        recipient_key: [3_u8; 32],
        observed_at: 10,
        epoch: 1,
        valid_from: 10,
        valid_until: 20,
    };
    let ack = responder
        .answer_challenge(b"present", [4_u8; 32], "scope:i", ctx)
        .expect("sign ack");
    let verified = verify(&ack, 15).expect("verify");
    assert_eq!(
        ExistenceResult::Present(verified.clone()).coalesced(),
        CoalescedExistence::VerifiedPresent(verified)
    );
}
