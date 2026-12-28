//! Defensive offline-replay integration tests for `id_core::existence_receipt`.
//!
//! Covers wire-format domain/tag/framing rejection, validity interval and
//! signature verification bounds, challenge/content presence proof binding,
//! non-escalation of unverified or indeterminate outcomes, and length-prefixed
//! canonical field isolation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::existence_receipt::{
    ASSERTION_VERIFIED_PRESENT, AckContext, AckError, CoalescedExistence, ExistenceEvidence,
    ExistenceResult, RECEIPT_DOMAIN, Responder, SignedAck, StoredUnverifiedObservation,
    TAG_ACCEPTED, TAG_RETAINED_UNTIL, check_presence, subject_digest, verify,
};

fn sample_responder(seed_byte: u8, identity: &str) -> Responder {
    let key = SigningKey::from_bytes(&[seed_byte; 32]);
    Responder::new(identity, key, [0x44u8; 32])
}

fn sample_context() -> AckContext {
    AckContext {
        receipt_id: [0x11u8; 32],
        recipient_key: [0x22u8; 32],
        observed_at: 1_000,
        epoch: 7,
        valid_from: 1_000,
        valid_until: 2_000,
    }
}

#[test]
fn offline_replay_wire_decode_rejects_wrong_domain_wrong_tags_truncation_and_trailing_bytes() {
    let responder = sample_responder(0xA1, "peer-alpha");
    let content = b"b19-existence-receipt-payload";
    let challenge = [0x33u8; 32];
    let ack = responder
        .answer_challenge(content, challenge, "workspace/docs", sample_context())
        .expect("valid challenge response should sign");

    let wire = ack.encode();
    let decoded = SignedAck::decode(&wire).expect("canonical wire bytes should decode");
    assert_eq!(decoded, ack);

    // Mutated domain prefix must fail closed as Malformed.
    let mut bad_domain = wire.clone();
    bad_domain[0] ^= 0xFF;
    assert_eq!(SignedAck::decode(&bad_domain), Err(AckError::Malformed));

    // Kind tag sits immediately after RECEIPT_DOMAIN + 32-byte receipt_id.
    let tag_idx = RECEIPT_DOMAIN.len() + 32;

    let mut accepted_tag = wire.clone();
    accepted_tag[tag_idx] = TAG_ACCEPTED;
    assert_eq!(
        SignedAck::decode(&accepted_tag),
        Err(AckError::WrongAssertion(TAG_ACCEPTED))
    );

    let mut retained_tag = wire.clone();
    retained_tag[tag_idx] = TAG_RETAINED_UNTIL;
    assert_eq!(
        SignedAck::decode(&retained_tag),
        Err(AckError::WrongAssertion(TAG_RETAINED_UNTIL))
    );

    let mut unknown_tag = wire.clone();
    unknown_tag[tag_idx] = 99;
    assert_eq!(
        SignedAck::decode(&unknown_tag),
        Err(AckError::UnknownAssertion(99))
    );

    // Truncating by 1 byte or appending 1 trailing byte must fail as Malformed.
    let truncated = &wire[..wire.len() - 1];
    assert_eq!(SignedAck::decode(truncated), Err(AckError::Malformed));

    let mut trailing = wire.clone();
    trailing.push(0x00);
    assert_eq!(SignedAck::decode(&trailing), Err(AckError::Malformed));

    // Corrupting the responder UTF-8 bytes must fail as Malformed.
    // Offset: domain + receipt_id(32) + tag(1) + challenge(32) + response(32)
    // + subject_digest(32) + responder_len(8)
    let responder_str_idx = RECEIPT_DOMAIN.len() + 32 + 1 + 32 + 32 + 32 + 8;
    let mut bad_utf8 = wire;
    bad_utf8[responder_str_idx] = 0xFF;
    assert_eq!(SignedAck::decode(&bad_utf8), Err(AckError::Malformed));
}

#[test]
fn offline_replay_verify_checks_interval_signature_and_time_bounds_fail_closed() {
    let responder = sample_responder(0xB2, "peer-beta");
    let content = b"interval-and-signature-check";
    let challenge = [0x55u8; 32];

    let inverted_ctx = AckContext {
        valid_from: 2_001,
        valid_until: 2_000,
        ..sample_context()
    };
    assert_eq!(
        responder.answer_challenge(content, challenge, "scope-a", inverted_ctx),
        Err(AckError::InvalidInterval)
    );

    let ack = responder
        .answer_challenge(content, challenge, "scope-a", sample_context())
        .expect("valid interval should sign");

    // Exact inclusive endpoints must verify; 1 tick outside must fail closed.
    let verified_start = verify(&ack, 1_000).expect("valid_from boundary should verify");
    assert_eq!(verified_start.assertion(), ASSERTION_VERIFIED_PRESENT);
    assert_eq!(verified_start.responder(), "peer-beta");
    assert_eq!(verified_start.scope(), "scope-a");
    assert_eq!(verified_start.epoch(), 7);
    assert_eq!(verified_start.observed_at(), 1_000);
    assert_eq!(verified_start.responder_key(), responder.verifying_key());
    assert_eq!(verified_start.subject_digest(), subject_digest(content));

    assert!(verify(&ack, 2_000).is_ok());
    assert_eq!(verify(&ack, 999), Err(AckError::NotYetValid));
    assert_eq!(verify(&ack, 2_001), Err(AckError::Expired));

    // Inverted interval on an already-constructed ack is rejected before expiry checks.
    let mut inverted_ack = ack.clone();
    inverted_ack.body.valid_from = 3_000;
    inverted_ack.body.valid_until = 2_000;
    assert_eq!(verify(&inverted_ack, 2_500), Err(AckError::InvalidInterval));

    // Mutating signed body fields must fail with BadSignature.
    let mut tampered_scope = ack.clone();
    tampered_scope.body.scope = "scope-b".to_owned();
    assert_eq!(verify(&tampered_scope, 1_500), Err(AckError::BadSignature));

    let mut tampered_epoch = ack.clone();
    tampered_epoch.body.epoch = 8;
    assert_eq!(verify(&tampered_epoch, 1_500), Err(AckError::BadSignature));

    let mut tampered_challenge = ack.clone();
    tampered_challenge.body.challenge[0] ^= 0x01;
    assert_eq!(
        verify(&tampered_challenge, 1_500),
        Err(AckError::BadSignature)
    );

    let mut tampered_recipient = ack.clone();
    tampered_recipient.body.recipient_key[0] ^= 0x01;
    assert_eq!(
        verify(&tampered_recipient, 1_500),
        Err(AckError::BadSignature)
    );

    let mut tampered_until = ack;
    tampered_until.body.valid_until = 9_999;
    assert_eq!(verify(&tampered_until, 1_500), Err(AckError::BadSignature));
}

#[test]
fn offline_replay_presence_proof_binds_challenge_and_content_strictly() {
    let responder = sample_responder(0xC3, "peer-gamma");
    let content = b"exact-presence-content";
    let challenge = [0x66u8; 32];

    let ack = responder
        .answer_challenge(content, challenge, "vault/items", sample_context())
        .expect("challenge response should sign");

    assert_eq!(check_presence(&ack.body, content), Ok(()));

    // Mutating content by 1 bit must fail presence proof check.
    let mut mutated_content = content.to_vec();
    mutated_content[0] ^= 0x01;
    assert_eq!(
        check_presence(&ack.body, &mutated_content),
        Err(AckError::PresenceMismatch)
    );

    // Replaying a response against a different challenge nonce must fail.
    let mut replayed_challenge = ack.body.clone();
    replayed_challenge.challenge[31] ^= 0x01;
    assert_eq!(
        check_presence(&replayed_challenge, content),
        Err(AckError::PresenceMismatch)
    );

    // Mutating the response digest itself must fail.
    let mut mutated_response = ack.body;
    mutated_response.response[15] ^= 0x80;
    assert_eq!(
        check_presence(&mutated_response, content),
        Err(AckError::PresenceMismatch)
    );
}

#[test]
fn offline_replay_stored_unverified_and_coalesced_outcomes_never_escalate() {
    let responder = sample_responder(0xD4, "peer-delta");
    let content = b"evidence-non-escalation";
    let challenge = [0x77u8; 32];
    let ack = responder
        .answer_challenge(content, challenge, "archive/s1", sample_context())
        .expect("challenge response should sign");
    let verified = verify(&ack, 1_200).expect("ack should verify");

    let unverified = ExistenceEvidence::StoredUnverified(StoredUnverifiedObservation {
        subject_digest: subject_digest(content),
        observed_at: 1_200,
        location: "local-cache-hint".to_owned(),
    });
    assert!(!unverified.proves_present());

    let proven = ExistenceEvidence::Ack(Box::new(verified.clone()));
    assert!(proven.proves_present());

    // Both NotPresent and Indeterminate collapse identically to NotVerified.
    assert!(!ExistenceResult::NotPresent.is_present());
    assert!(ExistenceResult::NotPresent.as_verified().is_none());
    assert_eq!(
        ExistenceResult::NotPresent.coalesced(),
        CoalescedExistence::NotVerified
    );

    assert!(!ExistenceResult::Indeterminate.is_present());
    assert!(ExistenceResult::Indeterminate.as_verified().is_none());
    assert_eq!(
        ExistenceResult::Indeterminate.coalesced(),
        CoalescedExistence::NotVerified
    );

    let present_res = ExistenceResult::Present(verified.clone());
    assert!(present_res.is_present());
    assert_eq!(present_res.as_verified(), Some(&verified));
    match present_res.coalesced() {
        CoalescedExistence::VerifiedPresent(inner) => {
            assert_eq!(inner.assertion(), ASSERTION_VERIFIED_PRESENT);
            assert_eq!(inner.subject_digest(), subject_digest(content));
        }
        CoalescedExistence::NotVerified => {
            panic!("Present outcome must coalesce to VerifiedPresent");
        }
    }
}

#[test]
fn offline_replay_canonical_bytes_length_prefixed_field_isolation() {
    let content = b"canonical-boundary-test";
    let challenge = [0x88u8; 32];

    let resp_ab = sample_responder(0xE5, "ab");
    let resp_a = sample_responder(0xE5, "a");

    let ack_ab_c = resp_ab
        .answer_challenge(content, challenge, "c", sample_context())
        .expect("ab/c should sign");
    let ack_a_bc = resp_a
        .answer_challenge(content, challenge, "bc", sample_context())
        .expect("a/bc should sign");

    assert_eq!(ack_ab_c.body.canonical_len(), ack_a_bc.body.canonical_len());
    assert_ne!(
        ack_ab_c.body.canonical_bytes(),
        ack_a_bc.body.canonical_bytes()
    );
    assert_ne!(ack_ab_c.signature, ack_a_bc.signature);

    let ack_longer = resp_ab
        .answer_challenge(content, challenge, "cd", sample_context())
        .expect("ab/cd should sign");
    assert_eq!(
        ack_longer.body.canonical_len(),
        ack_ab_c.body.canonical_len() + 1
    );
    assert_eq!(
        ack_longer.body.canonical_bytes().len(),
        ack_longer.body.canonical_len()
    );
}
