#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{AckContext, AckError, Responder, check_presence};

#[test]
fn check_presence_requires_both_matching_subject_digest_and_response() {
    let responder = Responder::new("r5", SigningKey::from_bytes(&[0x81; 32]), [0x11; 32]);
    let ctx = AckContext {
        receipt_id: [1; 32],
        recipient_key: [2; 32],
        observed_at: 10,
        epoch: 1,
        valid_from: 10,
        valid_until: 20,
    };
    let signed = responder
        .answer_challenge(b"original-content", [9; 32], "scope:x", ctx)
        .unwrap();

    assert_eq!(check_presence(&signed.body, b"original-content"), Ok(()));
    assert_eq!(
        check_presence(&signed.body, b"different-content"),
        Err(AckError::PresenceMismatch)
    );

    let mut bad_resp = signed.body.clone();
    bad_resp.response[0] ^= 0xff;
    assert_eq!(
        check_presence(&bad_resp, b"original-content"),
        Err(AckError::PresenceMismatch)
    );

    let mut bad_digest = signed.body;
    bad_digest.subject_digest[0] ^= 0xff;
    assert_eq!(
        check_presence(&bad_digest, b"original-content"),
        Err(AckError::PresenceMismatch)
    );
}
