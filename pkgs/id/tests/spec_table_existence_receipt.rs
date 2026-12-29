//! Spec-derived test table: `existence_receipt` B19 acks and evidence (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/existence_receipt.rs`:
//! - `ExistsAck` binds the B19 `verified_present` (`TAG_VERIFIED_PRESENT = 3`) receipt
//!   schema with domain prefix `RECEIPT_DOMAIN` and presence proof `PRESENCE_DOMAIN`.
//! - `ExistsAck::canonical_len()` equals `canonical_bytes().len()` for any responder
//!   and scope length; `is_valid_at(now)` holds iff `valid_from <= now <= valid_until`.
//! - `SignedAck::decode` rejects B19 `TAG_ACCEPTED` (`1`) and `TAG_RETAINED_UNTIL` (`2`)
//!   as `AckError::WrongAssertion(tag)`, unknown tags as `AckError::UnknownAssertion(tag)`,
//!   and domain corruption, truncation, or trailing bytes as `AckError::Malformed`.
//! - `Responder::answer_challenge` and `verify` reject empty intervals
//!   (`valid_from > valid_until`) with `AckError::InvalidInterval`; `verify` enforces
//!   strict Ed25519 signature verification before returning `NotYetValid` / `Expired`.
//! - `check_presence` verifies both `subject_digest` and `presence_response`, returning
//!   `AckError::PresenceMismatch` on any content or challenge mismatch.
//! - `ExistenceEvidence::proves_present()` is true only for `Ack`, never for
//!   `StoredUnverified`. `ExistenceResult::coalesced()` maps both `NotPresent` and
//!   `Indeterminate` to `CoalescedExistence::NotVerified`.
//!
//! Coverage statement: covers canonical wire round-trip and tag/framing errors,
//! validity-interval and signature gates, presence proofs, and evidence/result
//! coalescing invariants.

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{
    ASSERTION_VERIFIED_PRESENT, AckContext, AckError, CoalescedExistence, ExistenceEvidence,
    ExistenceResult, PRESENCE_DOMAIN, RECEIPT_DOMAIN, Responder, SignedAck,
    StoredUnverifiedObservation, TAG_ACCEPTED, TAG_RETAINED_UNTIL, TAG_VERIFIED_PRESENT,
    check_presence, presence_response, subject_digest, verify,
};

fn sample_ctx(valid_from: u64, valid_until: u64) -> AckContext {
    AckContext {
        receipt_id: [0x11; 32],
        recipient_key: [0x22; 32],
        observed_at: 1_000,
        epoch: 7,
        valid_from,
        valid_until,
    }
}

fn sample_responder() -> Responder {
    Responder::new(
        "responder-alpha",
        SigningKey::from_bytes(&[0x42; 32]),
        [0x33; 32],
    )
}

#[test]
fn spec_table_constants_and_canonical_roundtrip() -> Result<(), AckError> {
    assert_eq!(RECEIPT_DOMAIN, b"id-sync/b19-receipt/v1");
    assert_eq!(PRESENCE_DOMAIN, b"id-sync/b19-presence/v1");
    assert_eq!(TAG_ACCEPTED, 1);
    assert_eq!(TAG_RETAINED_UNTIL, 2);
    assert_eq!(TAG_VERIFIED_PRESENT, 3);
    assert_eq!(ASSERTION_VERIFIED_PRESENT, "verified_present");

    let responder = sample_responder();
    let content = b"deterministic-payload-bytes";
    let challenge = [0x55; 32];
    let ack =
        responder.answer_challenge(content, challenge, "tenant:acme", sample_ctx(100, 200))?;

    assert_eq!(ack.body.canonical_len(), ack.body.canonical_bytes().len());
    assert_eq!(ack.body.subject_digest, subject_digest(content));
    assert_eq!(ack.body.response, presence_response(&challenge, content));

    let wire = ack.encode();
    assert_eq!(wire.len(), ack.body.canonical_len() + 64);
    let decoded = SignedAck::decode(&wire)?;
    assert_eq!(decoded, ack);

    let verified = verify(&decoded, 150)?;
    assert_eq!(verified.assertion(), ASSERTION_VERIFIED_PRESENT);
    assert_eq!(verified.responder(), "responder-alpha");
    assert_eq!(verified.scope(), "tenant:acme");
    assert_eq!(verified.epoch(), 7);
    assert_eq!(verified.subject_digest(), subject_digest(content));
    assert_eq!(verified.observed_at(), 1_000);
    assert_eq!(verified.responder_key(), responder.verifying_key());
    Ok(())
}

#[test]
fn spec_table_decode_assertion_tags_and_framing_errors() -> Result<(), AckError> {
    let responder = sample_responder();
    let ack = responder.answer_challenge(b"hello", [0x01; 32], "scope:a", sample_ctx(10, 20))?;
    let wire = ack.encode();
    let tag_offset = RECEIPT_DOMAIN.len() + 32;

    let mut wrong_accepted = wire.clone();
    wrong_accepted[tag_offset] = TAG_ACCEPTED;

    let mut wrong_retained = wire.clone();
    wrong_retained[tag_offset] = TAG_RETAINED_UNTIL;

    let mut unknown_zero = wire.clone();
    unknown_zero[tag_offset] = 0;

    let mut unknown_four = wire.clone();
    unknown_four[tag_offset] = 4;

    let mut bad_domain = wire.clone();
    bad_domain[0] ^= 0xff;

    let mut trailing = wire.clone();
    trailing.push(0x00);

    let truncated = wire[..wire.len() - 1].to_vec();

    let cases: [(&str, Vec<u8>, AckError); 7] = [
        (
            "tag_accepted",
            wrong_accepted,
            AckError::WrongAssertion(TAG_ACCEPTED),
        ),
        (
            "tag_retained_until",
            wrong_retained,
            AckError::WrongAssertion(TAG_RETAINED_UNTIL),
        ),
        ("unknown_tag_0", unknown_zero, AckError::UnknownAssertion(0)),
        ("unknown_tag_4", unknown_four, AckError::UnknownAssertion(4)),
        ("corrupted_domain_prefix", bad_domain, AckError::Malformed),
        ("trailing_byte", trailing, AckError::Malformed),
        ("truncated_signature", truncated, AckError::Malformed),
    ];

    for (name, bytes, expected) in cases {
        assert_eq!(SignedAck::decode(&bytes), Err(expected), "case {name}");
    }
    Ok(())
}

#[test]
fn spec_table_validity_interval_and_signature_gates() -> Result<(), AckError> {
    let responder = sample_responder();
    assert_eq!(
        responder.answer_challenge(b"data", [0x02; 32], "scope:b", sample_ctx(200, 199)),
        Err(AckError::InvalidInterval)
    );

    let ack = responder.answer_challenge(b"data", [0x02; 32], "scope:b", sample_ctx(100, 200))?;
    let interval_cases: [(u64, bool, Result<(), AckError>); 5] = [
        (99, false, Err(AckError::NotYetValid)),
        (100, true, Ok(())),
        (150, true, Ok(())),
        (200, true, Ok(())),
        (201, false, Err(AckError::Expired)),
    ];
    for (now, valid_flag, expected) in interval_cases {
        assert_eq!(ack.body.is_valid_at(now), valid_flag, "is_valid_at({now})");
        assert_eq!(verify(&ack, now).map(|_| ()), expected, "verify({now})");
    }

    let mut tampered_sig = ack.clone();
    tampered_sig.signature[0] ^= 0x01;
    assert_eq!(verify(&tampered_sig, 150), Err(AckError::BadSignature));

    let mut tampered_body = ack.clone();
    tampered_body.body.epoch += 1;
    assert_eq!(verify(&tampered_body, 150), Err(AckError::BadSignature));

    let mut invalid_interval_after_sign = ack;
    invalid_interval_after_sign.body.valid_from = 300;
    assert_eq!(
        verify(&invalid_interval_after_sign, 150),
        Err(AckError::InvalidInterval)
    );
    Ok(())
}

#[test]
fn spec_table_presence_check_and_evidence_coalescing() -> Result<(), AckError> {
    let responder = sample_responder();
    let content = b"verified-blob";
    let challenge = [0xaa; 32];
    let ack = responder.answer_challenge(content, challenge, "scope:c", sample_ctx(1, 10))?;

    assert_eq!(check_presence(&ack.body, content), Ok(()));
    assert_eq!(
        check_presence(&ack.body, b"different-blob"),
        Err(AckError::PresenceMismatch)
    );

    let mut wrong_challenge = ack.body.clone();
    wrong_challenge.challenge[0] ^= 0xff;
    assert_eq!(
        check_presence(&wrong_challenge, content),
        Err(AckError::PresenceMismatch)
    );

    let verified = verify(&ack, 5)?;
    let ack_evidence = ExistenceEvidence::Ack(Box::new(verified.clone()));
    let unverified_evidence = ExistenceEvidence::StoredUnverified(StoredUnverifiedObservation {
        subject_digest: subject_digest(content),
        observed_at: 5,
        location: "local-disk".to_owned(),
    });
    assert!(ack_evidence.proves_present());
    assert!(!unverified_evidence.proves_present());

    let present = ExistenceResult::Present(verified.clone());
    assert!(present.is_present());
    assert_eq!(present.as_verified(), Some(&verified));
    assert_eq!(
        present.coalesced(),
        CoalescedExistence::VerifiedPresent(verified)
    );

    let not_present = ExistenceResult::NotPresent;
    assert!(!not_present.is_present());
    assert_eq!(not_present.as_verified(), None);
    assert_eq!(not_present.coalesced(), CoalescedExistence::NotVerified);

    let indeterminate = ExistenceResult::Indeterminate;
    assert!(!indeterminate.is_present());
    assert_eq!(indeterminate.as_verified(), None);
    assert_eq!(indeterminate.coalesced(), CoalescedExistence::NotVerified);
    Ok(())
}
