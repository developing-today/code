//! Existence receipt oracle: sign, encode, decode, verify, and presence check.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{AckContext, Responder, SignedAck, check_presence, verify};

#[test]
fn signed_ack_wire_roundtrip_verifies_and_checks_presence() {
    let key = SigningKey::from_bytes(&[11_u8; 32]);
    let responder = Responder::new("node-alpha", key, [22_u8; 32]);
    let content = b"verified-content-payload";
    let challenge = [33_u8; 32];
    let ctx = AckContext {
        receipt_id: [44_u8; 32],
        recipient_key: [55_u8; 32],
        observed_at: 100,
        epoch: 7,
        valid_from: 100,
        valid_until: 200,
    };

    let signed = responder
        .answer_challenge(content, challenge, "tenant:main", ctx)
        .expect("answer challenge");
    let wire = signed.encode();
    let decoded = SignedAck::decode(&wire).expect("decode wire");
    assert_eq!(decoded, signed);

    let verified = verify(&decoded, 150).expect("verify inside window");
    check_presence(&verified.ack.body, content).expect("presence matches");
}
