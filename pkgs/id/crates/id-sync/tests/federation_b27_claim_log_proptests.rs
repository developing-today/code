//! Property-based tests for `federation::slices::b27_claim_log`.
//!
//! Covers wire encode/decode round-trips, trailing-byte and unknown-tag
//! refusal, panic-free decoding of arbitrary bytes, `ClaimLog::append`
//! statement-size and non-empty field bounds, reply-to-reply correction
//! chains, signer-binding and signature enforcement, and the zero-verdict
//! reputation-evidence invariant (`alters_reputation_score == false`,
//! `reputation_delta == 0`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b05_signer_binding.rs"]
#[allow(dead_code)]
mod b05_signer_binding;

#[path = "../src/federation/slices/b27_claim_log.rs"]
#[allow(dead_code)]
mod b27_claim_log;

use b05_signer_binding::BindingRegistry;
use b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, EventBody, EventId, EventKind, MAX_STATEMENT_BYTES,
    SignedEvent, sign_event,
};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn non_empty_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,15}"
}

fn event_id_strategy() -> impl Strategy<Value = EventId> {
    prop::array::uniform32(any::<u8>())
}

fn bound_registry(pairs: &[(&str, &SigningKey)]) -> BindingRegistry {
    let mut reg = BindingRegistry::new();
    for (identity, sk) in pairs {
        reg.bind(identity, sk.verifying_key().to_bytes()).unwrap();
    }
    reg
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn signed_event_wire_roundtrip_and_framing_rejection(
        event_id in event_id_strategy(),
        target_id in prop::option::of(event_id_strategy()),
        author in non_empty_id_strategy(),
        subject in non_empty_id_strategy(),
        statement in prop::collection::vec(any::<u8>(), 1..=128),
        issued_at in any::<u64>(),
        policy_digest in prop::array::uniform32(any::<u8>()),
        expires_at in any::<u64>(),
        seed in 1u8..=200u8,
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
        bad_tag in prop::num::u8::ANY.prop_filter("non-claim-non-reply tag", |t| *t != 1 && *t != 2),
    ) {
        let sk = signing_key(seed);
        let kind = if target_id.is_some() {
            EventKind::Reply
        } else {
            EventKind::Claim
        };
        let body = EventBody {
            event_id,
            kind,
            author,
            author_key: sk.verifying_key().to_bytes(),
            subject,
            in_reply_to: target_id,
            statement,
            issued_at,
            policy_digest,
            expires_at,
        };
        let signed = sign_event(&body, &sk);
        let wire = signed.encode();

        let decoded = SignedEvent::decode(&wire).unwrap();
        prop_assert_eq!(decoded, signed);

        let mut with_trailing = wire.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(SignedEvent::decode(&with_trailing), Err(ClaimError::Malformed));

        let mut with_bad_tag = wire;
        let tag_pos = CLAIM_DOMAIN.len() + 32;
        with_bad_tag[tag_pos] = bad_tag;
        prop_assert_eq!(
            SignedEvent::decode(&with_bad_tag),
            Err(ClaimError::UnknownKind(bad_tag))
        );
    }

    #[test]
    fn decode_arbitrary_bytes_never_panics(raw in prop::collection::vec(any::<u8>(), 0..=512)) {
        let _ = SignedEvent::decode(&raw);
    }

    #[test]
    fn append_enforces_statement_size_and_nonempty_bounds(
        event_id_ok in event_id_strategy(),
        event_id_over in event_id_strategy(),
        overflow_extra in 1usize..=64usize,
        author in non_empty_id_strategy(),
        subject in non_empty_id_strategy(),
        seed in 1u8..=200u8,
    ) {
        prop_assume!(event_id_ok != event_id_over);
        let sk = signing_key(seed);
        let vk = sk.verifying_key().to_bytes();
        let reg = bound_registry(&[(author.as_str(), &sk)]);
        let mut log = ClaimLog::new();

        // Empty author, empty subject, and empty statement must all be rejected.
        let empty_author = sign_event(
            &EventBody {
                event_id: event_id_over,
                kind: EventKind::Claim,
                author: String::new(),
                author_key: vk,
                subject: subject.clone(),
                in_reply_to: None,
                statement: vec![b'a'],
                issued_at: 10,
                policy_digest: [1u8; 32],
                expires_at: 100,
            },
            &sk,
        );
        prop_assert_eq!(log.append(&reg, &empty_author.encode()), Err(ClaimError::EmptyAuthor));

        let empty_subject = sign_event(
            &EventBody {
                event_id: event_id_over,
                kind: EventKind::Claim,
                author: author.clone(),
                author_key: vk,
                subject: String::new(),
                in_reply_to: None,
                statement: vec![b'a'],
                issued_at: 10,
                policy_digest: [1u8; 32],
                expires_at: 100,
            },
            &sk,
        );
        prop_assert_eq!(log.append(&reg, &empty_subject.encode()), Err(ClaimError::EmptySubject));

        let empty_stmt = sign_event(
            &EventBody {
                event_id: event_id_over,
                kind: EventKind::Claim,
                author: author.clone(),
                author_key: vk,
                subject: subject.clone(),
                in_reply_to: None,
                statement: Vec::new(),
                issued_at: 10,
                policy_digest: [1u8; 32],
                expires_at: 100,
            },
            &sk,
        );
        prop_assert_eq!(log.append(&reg, &empty_stmt.encode()), Err(ClaimError::EmptyStatement));

        // Oversized statement (> MAX_STATEMENT_BYTES) is rejected.
        let oversized_len = MAX_STATEMENT_BYTES + overflow_extra;
        let oversized = sign_event(
            &EventBody {
                event_id: event_id_over,
                kind: EventKind::Claim,
                author: author.clone(),
                author_key: vk,
                subject: subject.clone(),
                in_reply_to: None,
                statement: vec![b'x'; oversized_len],
                issued_at: 10,
                policy_digest: [1u8; 32],
                expires_at: 100,
            },
            &sk,
        );
        prop_assert_eq!(
            log.append(&reg, &oversized.encode()),
            Err(ClaimError::StatementTooLarge {
                len: oversized_len,
                max: MAX_STATEMENT_BYTES,
            })
        );
        prop_assert!(log.is_empty());

        // Exact MAX_STATEMENT_BYTES is accepted.
        let exact_max = sign_event(
            &EventBody {
                event_id: event_id_ok,
                kind: EventKind::Claim,
                author,
                author_key: vk,
                subject,
                in_reply_to: None,
                statement: vec![b'y'; MAX_STATEMENT_BYTES],
                issued_at: 10,
                policy_digest: [1u8; 32],
                expires_at: 100,
            },
            &sk,
        );
        prop_assert_eq!(log.append(&reg, &exact_max.encode()), Ok(event_id_ok));
        prop_assert_eq!(log.len(), 1);
    }

    #[test]
    fn append_reply_chain_duplicate_and_evidence_invariants(
        claim_id in event_id_strategy(),
        reply_id in event_id_strategy(),
        correction_id in event_id_strategy(),
        missing_target in event_id_strategy(),
        claimant in non_empty_id_strategy(),
        subject in non_empty_id_strategy(),
        other_subject in non_empty_id_strategy(),
        stmt_claim in prop::collection::vec(any::<u8>(), 1..=64),
        stmt_reply in prop::collection::vec(any::<u8>(), 1..=64),
        stmt_corr in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        prop_assume!(claim_id != reply_id && claim_id != correction_id && reply_id != correction_id);
        prop_assume!(missing_target != claim_id && missing_target != reply_id);
        prop_assume!(claimant != subject && subject != other_subject);

        let sk_claimant = signing_key(11);
        let sk_subject = signing_key(22);
        let reg = bound_registry(&[
            (claimant.as_str(), &sk_claimant),
            (subject.as_str(), &sk_subject),
        ]);
        let mut log = ClaimLog::new();

        // Reply before target exists fails with UnknownTarget.
        let premature_reply = sign_event(
            &EventBody {
                event_id: reply_id,
                kind: EventKind::Reply,
                author: subject.clone(),
                author_key: sk_subject.verifying_key().to_bytes(),
                subject: subject.clone(),
                in_reply_to: Some(missing_target),
                statement: stmt_reply.clone(),
                issued_at: 20,
                policy_digest: [2u8; 32],
                expires_at: 200,
            },
            &sk_subject,
        );
        prop_assert_eq!(
            log.append(&reg, &premature_reply.encode()),
            Err(ClaimError::UnknownTarget(missing_target))
        );

        // Append claim.
        let claim = sign_event(
            &EventBody {
                event_id: claim_id,
                kind: EventKind::Claim,
                author: claimant.clone(),
                author_key: sk_claimant.verifying_key().to_bytes(),
                subject: subject.clone(),
                in_reply_to: None,
                statement: stmt_claim,
                issued_at: 10,
                policy_digest: [1u8; 32],
                expires_at: 200,
            },
            &sk_claimant,
        );
        let claim_wire = claim.encode();
        prop_assert_eq!(log.append(&reg, &claim_wire), Ok(claim_id));
        // Duplicate event id is refused.
        prop_assert_eq!(log.append(&reg, &claim_wire), Err(ClaimError::DuplicateId(claim_id)));

        // Reply with wrong subject is refused.
        let wrong_subject_reply = sign_event(
            &EventBody {
                event_id: reply_id,
                kind: EventKind::Reply,
                author: subject.clone(),
                author_key: sk_subject.verifying_key().to_bytes(),
                subject: other_subject.clone(),
                in_reply_to: Some(claim_id),
                statement: stmt_reply.clone(),
                issued_at: 20,
                policy_digest: [2u8; 32],
                expires_at: 200,
            },
            &sk_subject,
        );
        prop_assert_eq!(
            log.append(&reg, &wrong_subject_reply.encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: subject.clone(),
                reply_subject: other_subject,
            })
        );

        // Valid reply and reply-to-reply correction both succeed.
        let reply = sign_event(
            &EventBody {
                event_id: reply_id,
                kind: EventKind::Reply,
                author: subject.clone(),
                author_key: sk_subject.verifying_key().to_bytes(),
                subject: subject.clone(),
                in_reply_to: Some(claim_id),
                statement: stmt_reply,
                issued_at: 20,
                policy_digest: [2u8; 32],
                expires_at: 200,
            },
            &sk_subject,
        );
        prop_assert_eq!(log.append(&reg, &reply.encode()), Ok(reply_id));

        let correction = sign_event(
            &EventBody {
                event_id: correction_id,
                kind: EventKind::Reply,
                author: claimant,
                author_key: sk_claimant.verifying_key().to_bytes(),
                subject,
                in_reply_to: Some(reply_id),
                statement: stmt_corr,
                issued_at: 30,
                policy_digest: [3u8; 32],
                expires_at: 200,
            },
            &sk_claimant,
        );
        prop_assert_eq!(log.append(&reg, &correction.encode()), Ok(correction_id));
        prop_assert_eq!(log.len(), 3);

        // No evidence record may alter reputation score.
        let evidence: Vec<_> = log.evidence().collect();
        prop_assert_eq!(evidence.len(), 3);
        for ev in &evidence {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    #[test]
    fn append_rejects_unbound_mismatched_and_tampered_signatures(
        event_id in event_id_strategy(),
        flip_idx in 0usize..64usize,
        flip_mask in 1u8..=255u8,
    ) {
        let sk_bound = signing_key(33);
        let sk_unbound = signing_key(44);
        let reg = bound_registry(&[("alice", &sk_bound)]);
        let mut log = ClaimLog::new();

        // Unbound key fails binding.
        let unbound_ev = sign_event(
            &EventBody {
                event_id,
                kind: EventKind::Claim,
                author: String::from("bob"),
                author_key: sk_unbound.verifying_key().to_bytes(),
                subject: String::from("charlie"),
                in_reply_to: None,
                statement: b"allegation".to_vec(),
                issued_at: 10,
                policy_digest: [1u8; 32],
                expires_at: 100,
            },
            &sk_unbound,
        );
        prop_assert!(matches!(
            log.append(&reg, &unbound_ev.encode()),
            Err(ClaimError::Binding(_))
        ));

        // Bound key claiming wrong identity fails binding.
        let mismatched_ev = sign_event(
            &EventBody {
                event_id,
                kind: EventKind::Claim,
                author: String::from("mallory"),
                author_key: sk_bound.verifying_key().to_bytes(),
                subject: String::from("charlie"),
                in_reply_to: None,
                statement: b"allegation".to_vec(),
                issued_at: 10,
                policy_digest: [1u8; 32],
                expires_at: 100,
            },
            &sk_bound,
        );
        prop_assert!(matches!(
            log.append(&reg, &mismatched_ev.encode()),
            Err(ClaimError::Binding(_))
        ));

        // Tampered signature byte fails verification.
        let mut valid_ev = sign_event(
            &EventBody {
                event_id,
                kind: EventKind::Claim,
                author: String::from("alice"),
                author_key: sk_bound.verifying_key().to_bytes(),
                subject: String::from("charlie"),
                in_reply_to: None,
                statement: b"allegation".to_vec(),
                issued_at: 10,
                policy_digest: [1u8; 32],
                expires_at: 100,
            },
            &sk_bound,
        );
        valid_ev.signature[flip_idx] ^= flip_mask;
        prop_assert!(matches!(
            log.append(&reg, &valid_ev.encode()),
            Err(ClaimError::Binding(_))
        ));
        prop_assert!(log.is_empty());
    }
}
