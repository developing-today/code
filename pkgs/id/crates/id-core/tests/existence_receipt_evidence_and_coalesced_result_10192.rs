#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{
    AckContext, CoalescedExistence, ExistenceEvidence, ExistenceResult, Responder,
    StoredUnverifiedObservation, subject_digest, verify,
};

#[test]
fn stored_unverified_never_proves_present_and_coalescing_hides_negative_distinction() {
    let responder = Responder::new("r6", SigningKey::from_bytes(&[0x91; 32]), [0x22; 32]);
    let ctx = AckContext {
        receipt_id: [1; 32],
        recipient_key: [2; 32],
        observed_at: 50,
        epoch: 1,
        valid_from: 50,
        valid_until: 100,
    };
    let signed = responder
        .answer_challenge(b"verified-blob", [5; 32], "scope:y", ctx)
        .unwrap();
    let verified = verify(&signed, 75).unwrap();

    let ack_evidence = ExistenceEvidence::Ack(Box::new(verified.clone()));
    assert!(ack_evidence.proves_present());

    let local_obs = ExistenceEvidence::StoredUnverified(StoredUnverifiedObservation {
        subject_digest: subject_digest(b"verified-blob"),
        observed_at: 75,
        location: "laptop/h1/tmp/blob".to_owned(),
    });
    assert!(!local_obs.proves_present());

    assert_eq!(
        ExistenceResult::Present(verified.clone()).coalesced(),
        CoalescedExistence::VerifiedPresent(verified)
    );
    assert_eq!(
        ExistenceResult::NotPresent.coalesced(),
        CoalescedExistence::NotVerified
    );
    assert_eq!(
        ExistenceResult::Indeterminate.coalesced(),
        CoalescedExistence::NotVerified
    );
}
