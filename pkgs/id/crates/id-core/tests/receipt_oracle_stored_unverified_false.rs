//! Existence receipt oracle: `StoredUnverifiedObservation` is never proof of presence.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{
    AckContext, ExistenceEvidence, Responder, StoredUnverifiedObservation, subject_digest, verify,
};

#[test]
fn stored_unverified_never_proves_present_while_verified_ack_does() {
    let obs = StoredUnverifiedObservation {
        subject_digest: subject_digest(b"local-bytes"),
        observed_at: 42,
        location: "disk://local".to_owned(),
    };
    let unverified = ExistenceEvidence::StoredUnverified(obs);
    assert!(!unverified.proves_present());

    let key = SigningKey::from_bytes(&[20_u8; 32]);
    let responder = Responder::new("node-kappa", key, [1_u8; 32]);
    let ctx = AckContext {
        receipt_id: [2_u8; 32],
        recipient_key: [3_u8; 32],
        observed_at: 42,
        epoch: 1,
        valid_from: 40,
        valid_until: 60,
    };
    let ack = responder
        .answer_challenge(b"local-bytes", [4_u8; 32], "scope:h", ctx)
        .expect("sign ack");
    let verified = verify(&ack, 45).expect("verify ack");
    let evidence = ExistenceEvidence::Ack(Box::new(verified));
    assert!(evidence.proves_present());
}
