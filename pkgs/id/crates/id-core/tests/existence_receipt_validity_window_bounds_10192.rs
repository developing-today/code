#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{AckContext, AckError, Responder, verify};

#[test]
fn enforces_inclusive_validity_bounds_and_rejects_inverted_interval() {
    let responder = Responder::new("r3", SigningKey::from_bytes(&[0x61; 32]), [0xdd; 32]);

    let bad_ctx = AckContext {
        receipt_id: [1; 32],
        recipient_key: [2; 32],
        observed_at: 50,
        epoch: 1,
        valid_from: 201,
        valid_until: 200,
    };
    assert_eq!(
        responder
            .answer_challenge(b"x", [3; 32], "s", bad_ctx)
            .unwrap_err(),
        AckError::InvalidInterval
    );

    let ok_ctx = AckContext {
        receipt_id: [1; 32],
        recipient_key: [2; 32],
        observed_at: 100,
        epoch: 1,
        valid_from: 100,
        valid_until: 200,
    };
    let signed = responder
        .answer_challenge(b"x", [3; 32], "s", ok_ctx)
        .unwrap();

    assert_eq!(verify(&signed, 99).unwrap_err(), AckError::NotYetValid);
    assert!(verify(&signed, 100).is_ok());
    assert!(verify(&signed, 200).is_ok());
    assert_eq!(verify(&signed, 201).unwrap_err(), AckError::Expired);
}
