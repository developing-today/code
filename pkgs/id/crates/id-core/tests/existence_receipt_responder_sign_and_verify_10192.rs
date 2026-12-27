#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{
    ASSERTION_VERIFIED_PRESENT, AckContext, Responder, verify,
};

#[test]
fn responder_issues_verifiable_ack_binding_identity_scope_and_epoch() {
    let key = SigningKey::from_bytes(&[0x31; 32]);
    let policy_digest = [0xaa; 32];
    let responder = Responder::new("node-north", key, policy_digest);
    let ctx = AckContext {
        receipt_id: [0x01; 32],
        recipient_key: [0x02; 32],
        observed_at: 500,
        epoch: 7,
        valid_from: 500,
        valid_until: 600,
    };

    let signed = responder
        .answer_challenge(b"payload-bytes", [0x03; 32], "tenant:alpha/ns:docs", ctx)
        .unwrap();
    assert_eq!(signed.body.responder_key, responder.verifying_key());
    assert_eq!(signed.body.policy_digest, policy_digest);

    let verified = verify(&signed, 550).unwrap();
    assert_eq!(verified.assertion(), ASSERTION_VERIFIED_PRESENT);
    assert_eq!(verified.responder(), "node-north");
    assert_eq!(verified.scope(), "tenant:alpha/ns:docs");
    assert_eq!(verified.epoch(), 7);
}
