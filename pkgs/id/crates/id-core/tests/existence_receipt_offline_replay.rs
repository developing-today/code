//! Offline-replay verification tests for `id_core::existence_receipt`.
//!
//! Exercises B19 `verified_present` wire encode/decode round-trips, trailing-byte
//! and wrong/unknown assertion-tag rejection, strict Ed25519 signature and
//! tamper detection, logical-time validity interval boundaries (`NotYetValid`,
//! `Expired`, `InvalidInterval`), presence challenge-response binding, and
//! `StoredUnverifiedObservation` non-proof / `ExistenceResult::coalesced` semantics.

use std::error::Error;

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{
    AckContext, AckError, CoalescedExistence, ExistenceEvidence, ExistenceResult, Responder,
    SignedAck, StoredUnverifiedObservation, TAG_ACCEPTED, check_presence, subject_digest, verify,
};

fn mk_responder(seed: u8) -> Responder {
    let key = SigningKey::from_bytes(&[seed; 32]);
    Responder::new("responder-a.example", key, [0xAB; 32])
}

fn mk_context(valid_from: u64, valid_until: u64) -> AckContext {
    AckContext {
        receipt_id: [0x11; 32],
        recipient_key: [0x22; 32],
        observed_at: valid_from,
        epoch: 7,
        valid_from,
        valid_until,
    }
}

#[test]
fn signed_ack_wire_roundtrip_presence_and_validity_boundaries() -> Result<(), Box<dyn Error>> {
    let responder = mk_responder(1);
    let content = b"immutable-offline-replay-payload";
    let challenge = [0x5A; 32];
    let ctx = mk_context(100, 200);

    let ack = responder.answer_challenge(content, challenge, "tenant:alpha", ctx)?;
    let wire = ack.encode();
    let decoded = SignedAck::decode(&wire)?;
    assert_eq!(decoded, ack);

    // Exact interval boundaries: valid_from (100) and valid_until (200) pass;
    // 99 -> NotYetValid, 201 -> Expired.
    let verified_start = verify(&decoded, 100)?;
    assert_eq!(verified_start.responder(), "responder-a.example");
    assert_eq!(verified_start.scope(), "tenant:alpha");
    assert_eq!(verified_start.epoch(), 7);
    assert_eq!(verified_start.subject_digest(), subject_digest(content));
    assert_eq!(verified_start.responder_key(), responder.verifying_key());

    let _verified_end = verify(&decoded, 200)?;
    assert_eq!(verify(&decoded, 99), Err(AckError::NotYetValid));
    assert_eq!(verify(&decoded, 201), Err(AckError::Expired));

    // Presence proof binds both subject_digest and challenge response to exact content.
    check_presence(&verified_start.ack.body, content)?;
    assert_eq!(
        check_presence(&verified_start.ack.body, b"tampered-payload"),
        Err(AckError::PresenceMismatch)
    );
    Ok(())
}

#[test]
fn malformed_wire_wrong_assertion_and_tampered_signature_fail_closed()
-> Result<(), Box<dyn Error>> {
    let responder = mk_responder(2);
    let content = b"payload-v2";
    let ack = responder.answer_challenge(content, [0x33; 32], "tenant:beta", mk_context(10, 50))?;
    let wire = ack.encode();

    // Trailing byte must be rejected as Malformed.
    let mut trailing = wire.clone();
    trailing.push(0x00);
    assert_eq!(SignedAck::decode(&trailing), Err(AckError::Malformed));

    // Empty interval rejected at issuance and verification.
    assert_eq!(
        responder.answer_challenge(content, [0x33; 32], "tenant:beta", mk_context(51, 50)),
        Err(AckError::InvalidInterval)
    );

    // Flipping a signature byte fails strict Ed25519 verification.
    let mut bad_sig = ack.clone();
    bad_sig.signature[0] ^= 0xFF;
    assert_eq!(verify(&bad_sig, 25), Err(AckError::BadSignature));

    // Mutating signed body scope without re-signing fails BadSignature.
    let mut bad_scope = ack.clone();
    bad_scope.body.scope = "tenant:other".to_owned();
    assert_eq!(verify(&bad_scope, 25), Err(AckError::BadSignature));

    // Swapping B19 kind tag (right after RECEIPT_DOMAIN + 32-byte receipt_id) to TAG_ACCEPTED
    // must be rejected as WrongAssertion(TAG_ACCEPTED), and 0xFF as UnknownAssertion(0xFF).
    let tag_offset = id_core::existence_receipt::RECEIPT_DOMAIN.len() + 32;
    let mut wrong_kind = wire.clone();
    wrong_kind[tag_offset] = TAG_ACCEPTED;
    assert_eq!(
        SignedAck::decode(&wrong_kind),
        Err(AckError::WrongAssertion(TAG_ACCEPTED))
    );

    let mut unknown_kind = wire;
    unknown_kind[tag_offset] = 0xFF;
    assert_eq!(
        SignedAck::decode(&unknown_kind),
        Err(AckError::UnknownAssertion(0xFF))
    );
    Ok(())
}

#[test]
fn stored_unverified_never_proves_present_and_coalescing_preserves_present()
-> Result<(), Box<dyn Error>> {
    let obs = StoredUnverifiedObservation {
        subject_digest: subject_digest(b"raw-bytes"),
        observed_at: 42,
        location: "disk://local/cache".to_owned(),
    };
    let ev_unverified = ExistenceEvidence::StoredUnverified(obs);
    assert!(!ev_unverified.proves_present());

    let responder = mk_responder(3);
    let ack = responder.answer_challenge(
        b"raw-bytes",
        [0x77; 32],
        "tenant:gamma",
        mk_context(10, 100),
    )?;
    let verified = verify(&ack, 42)?;
    let ev_verified = ExistenceEvidence::Ack(Box::new(verified.clone()));
    assert!(ev_verified.proves_present());

    // NotPresent and Indeterminate stay distinct internally, and both coalesce to NotVerified.
    assert_ne!(ExistenceResult::NotPresent, ExistenceResult::Indeterminate);
    assert_eq!(
        ExistenceResult::NotPresent.coalesced(),
        CoalescedExistence::NotVerified
    );
    assert_eq!(
        ExistenceResult::Indeterminate.coalesced(),
        CoalescedExistence::NotVerified
    );
    assert_eq!(
        ExistenceResult::Present(verified.clone()).coalesced(),
        CoalescedExistence::VerifiedPresent(verified)
    );
    Ok(())
}
