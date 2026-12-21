#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{AckContext, AckError, Responder, SignedAck, verify};

#[test]
fn signed_ack_encode_decode_roundtrips_and_rejects_truncation_or_trailing() {
    let responder = Responder::new("r1", SigningKey::from_bytes(&[0x41; 32]), [0xbb; 32]);
    let ctx = AckContext {
        receipt_id: [1; 32],
        recipient_key: [2; 32],
        observed_at: 10,
        epoch: 2,
        valid_from: 10,
        valid_until: 20,
    };
    let signed = responder
        .answer_challenge(b"exact-bytes", [3; 32], "scope:one", ctx)
        .unwrap();

    let wire = signed.encode();
    let decoded = SignedAck::decode(&wire).unwrap();
    assert_eq!(decoded, signed);
    verify(&decoded, 15).unwrap();

    let mut trailing = wire.clone();
    trailing.push(0x00);
    assert_eq!(
        SignedAck::decode(&trailing).unwrap_err(),
        AckError::Malformed
    );

    assert_eq!(
        SignedAck::decode(&wire[..wire.len() - 1]).unwrap_err(),
        AckError::Malformed
    );

    let mut bad_domain = wire;
    bad_domain[0] ^= 0xff;
    assert_eq!(
        SignedAck::decode(&bad_domain).unwrap_err(),
        AckError::Malformed
    );
}
