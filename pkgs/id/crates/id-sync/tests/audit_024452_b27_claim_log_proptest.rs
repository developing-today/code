//! Property-based tests for `federation::slices::b27_claim_log`.
//!
//! Covers canonical `SignedEvent` wire encode/decode round-trips and strict
//! framing (trailing-byte, prefix-truncation, unknown-kind-tag, and fuzz
//! rejection), `ClaimLog::append` validation boundaries and rollback atomicity,
//! equal statement limits for claims and replies, reply-to-reply chains,
//! summary/query invariants, and zero-verdict reputation evidence (S1.92–S1.98).

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../src/federation/slices/b05_signer_binding.rs"]
#[allow(dead_code)]
mod b05_signer_binding;

#[path = "../src/federation/slices/b27_claim_log.rs"]
#[allow(dead_code)]
mod b27_claim_log;

use std::collections::BTreeSet;

use b05_signer_binding::BindingRegistry;
use b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, EventBody, EventId, EventKind, MAX_STATEMENT_BYTES,
    SignedEvent, sign_event,
};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

fn key_for(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,14}"
}

fn arb_event_id() -> impl Strategy<Value = EventId> {
    prop::array::uniform32(any::<u8>())
}

fn build_body(
    event_id: EventId,
    kind: EventKind,
    author: String,
    key: &SigningKey,
    subject: String,
    in_reply_to: Option<EventId>,
    statement: Vec<u8>,
    issued_at: u64,
    policy_digest: [u8; 32],
    expires_at: u64,
) -> EventBody {
    EventBody {
        event_id,
        kind,
        author,
        author_key: key.verifying_key().to_bytes(),
        subject,
        in_reply_to,
        statement,
        issued_at,
        policy_digest,
        expires_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn wire_encode_decode_roundtrip_and_strict_framing(
        event_id in arb_event_id(),
        target_id in prop::option::of(arb_event_id()),
        author in arb_ident(),
        subject in arb_ident(),
        statement in prop::collection::vec(any::<u8>(), 1..=256),
        issued_at in any::<u64>(),
        policy_digest in prop::array::uniform32(any::<u8>()),
        expires_at in any::<u64>(),
        key_seed in 1u8..=250u8,
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
        bad_tag in prop_oneof![Just(0u8), 3u8..=255u8],
        cut_pct in 0usize..100usize,
    ) {
        let sk = key_for(key_seed);
        let (kind, in_reply_to) = match target_id {
            Some(tid) => (EventKind::Reply, Some(tid)),
            None => (EventKind::Claim, None),
        };
        let body = build_body(
            event_id,
            kind,
            author,
            &sk,
            subject,
            in_reply_to,
            statement,
            issued_at,
            policy_digest,
            expires_at,
        );
        let signed = sign_event(&body, &sk);
        let wire = signed.encode();

        let decoded = SignedEvent::decode(&wire).unwrap();
        prop_assert_eq!(&decoded, &signed);
        prop_assert_eq!(decoded.encode(), wire.clone());

        // Trailing bytes are strictly refused.
        let mut with_extra = wire.clone();
        with_extra.extend_from_slice(&trailing);
        prop_assert_eq!(SignedEvent::decode(&with_extra), Err(ClaimError::Malformed));

        // Unknown kind tag byte is refused with UnknownKind.
        let tag_offset = CLAIM_DOMAIN.len() + 32;
        let mut with_bad_tag = wire.clone();
        with_bad_tag[tag_offset] = bad_tag;
        prop_assert_eq!(
            SignedEvent::decode(&with_bad_tag),
            Err(ClaimError::UnknownKind(bad_tag))
        );

        // Strict prefix truncation fails without panicking.
        let cut = ((wire.len() * cut_pct) / 100).min(wire.len().saturating_sub(1));
        prop_assert!(SignedEvent::decode(&wire[..cut]).is_err());
    }

    #[test]
    fn append_validation_boundaries_equal_limits_and_rollback(
        claim_id in arb_event_id(),
        reply_id in arb_event_id(),
        unknown_target in arb_event_id(),
        author in arb_ident(),
        subject in arb_ident(),
        other_subject in arb_ident(),
        over_extra in 1usize..=64usize,
        fill_byte in any::<u8>(),
        issued_at in any::<u64>(),
        expires_at in any::<u64>(),
    ) {
        prop_assume!(claim_id != reply_id);
        prop_assume!(unknown_target != claim_id);
        prop_assume!(subject != other_subject);

        let sk_author = key_for(11);
        let sk_subject = key_for(22);
        let sk_unbound = key_for(33);
        let mut reg = BindingRegistry::new();
        reg.bind(&author, sk_author.verifying_key().to_bytes()).unwrap();
        reg.bind(&subject, sk_subject.verifying_key().to_bytes()).unwrap();

        let mut log = ClaimLog::new();
        let digest = [0x42u8; 32];

        // Empty author, subject, statement, and oversized statement are rejected without mutation.
        let empty_author = sign_event(
            &build_body(claim_id, EventKind::Claim, String::new(), &sk_author, subject.clone(), None, vec![1], issued_at, digest, expires_at),
            &sk_author,
        );
        prop_assert_eq!(log.append(&reg, &empty_author.encode()), Err(ClaimError::EmptyAuthor));

        let empty_subject = sign_event(
            &build_body(claim_id, EventKind::Claim, author.clone(), &sk_author, String::new(), None, vec![1], issued_at, digest, expires_at),
            &sk_author,
        );
        prop_assert_eq!(log.append(&reg, &empty_subject.encode()), Err(ClaimError::EmptySubject));

        let empty_stmt = sign_event(
            &build_body(claim_id, EventKind::Claim, author.clone(), &sk_author, subject.clone(), None, Vec::new(), issued_at, digest, expires_at),
            &sk_author,
        );
        prop_assert_eq!(log.append(&reg, &empty_stmt.encode()), Err(ClaimError::EmptyStatement));

        let oversized = sign_event(
            &build_body(
                claim_id,
                EventKind::Claim,
                author.clone(),
                &sk_author,
                subject.clone(),
                None,
                vec![fill_byte; MAX_STATEMENT_BYTES + over_extra],
                issued_at,
                digest,
                expires_at,
            ),
            &sk_author,
        );
        prop_assert_eq!(
            log.append(&reg, &oversized.encode()),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + over_extra,
                max: MAX_STATEMENT_BYTES,
            })
        );

        // Unbound key fails with ClaimError::Binding.
        let unbound_claim = sign_event(
            &build_body(claim_id, EventKind::Claim, author.clone(), &sk_unbound, subject.clone(), None, vec![1], issued_at, digest, expires_at),
            &sk_unbound,
        );
        prop_assert!(matches!(
            log.append(&reg, &unbound_claim.encode()),
            Err(ClaimError::Binding(_))
        ));
        prop_assert!(log.is_empty());

        // Exact MAX_STATEMENT_BYTES is accepted for both a Claim and a Reply (equal opportunity).
        let max_claim = sign_event(
            &build_body(
                claim_id,
                EventKind::Claim,
                author.clone(),
                &sk_author,
                subject.clone(),
                None,
                vec![fill_byte; MAX_STATEMENT_BYTES],
                issued_at,
                digest,
                expires_at,
            ),
            &sk_author,
        );
        prop_assert_eq!(log.append(&reg, &max_claim.encode()), Ok(claim_id));

        // Duplicate ID is rejected without mutating log.
        prop_assert_eq!(log.append(&reg, &max_claim.encode()), Err(ClaimError::DuplicateId(claim_id)));
        prop_assert_eq!(log.len(), 1);

        // Reply to unknown target fails.
        let bad_target_reply = sign_event(
            &build_body(reply_id, EventKind::Reply, subject.clone(), &sk_subject, subject.clone(), Some(unknown_target), vec![2], issued_at, digest, expires_at),
            &sk_subject,
        );
        prop_assert_eq!(
            log.append(&reg, &bad_target_reply.encode()),
            Err(ClaimError::UnknownTarget(unknown_target))
        );

        // Reply with mismatched subject fails.
        let mismatch_reply = sign_event(
            &build_body(reply_id, EventKind::Reply, subject.clone(), &sk_subject, other_subject.clone(), Some(claim_id), vec![2], issued_at, digest, expires_at),
            &sk_subject,
        );
        prop_assert_eq!(
            log.append(&reg, &mismatch_reply.encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: subject.clone(),
                reply_subject: other_subject,
            })
        );
        prop_assert_eq!(log.len(), 1);

        // Exact MAX_STATEMENT_BYTES Reply succeeds.
        let max_reply = sign_event(
            &build_body(
                reply_id,
                EventKind::Reply,
                subject.clone(),
                &sk_subject,
                subject.clone(),
                Some(claim_id),
                vec![fill_byte; MAX_STATEMENT_BYTES],
                issued_at,
                digest,
                expires_at,
            ),
            &sk_subject,
        );
        prop_assert_eq!(log.append(&reg, &max_reply.encode()), Ok(reply_id));
        prop_assert_eq!(log.len(), 2);
        prop_assert_eq!(log.replies_to(&claim_id).len(), 1);
    }

    #[test]
    fn claim_reply_chains_summary_and_zero_verdict_evidence_invariants(
        specs in prop::collection::vec((0usize..4usize, 0usize..4usize, prop::bool::ANY, 1usize..=64usize), 1..=16),
    ) {
        let actors = ["srv-a", "srv-b", "srv-c", "srv-d"];
        let keys = [key_for(1), key_for(2), key_for(3), key_for(4)];
        let mut reg = BindingRegistry::new();
        for (name, sk) in actors.iter().zip(keys.iter()) {
            reg.bind(name, sk.verifying_key().to_bytes()).unwrap();
        }

        let mut log = ClaimLog::new();
        let mut inserted_ids: Vec<(EventId, String)> = Vec::new();
        let mut expected_claims = 0usize;
        let mut expected_replies = 0usize;
        let mut expected_authors = BTreeSet::new();
        let mut expected_subjects = BTreeSet::new();

        for (idx, (a_idx, s_idx, want_reply, stmt_len)) in specs.into_iter().enumerate() {
            let mut eid = [0u8; 32];
            eid[0] = (idx as u8).wrapping_add(1);
            eid[31] = (a_idx as u8) ^ ((s_idx as u8) << 4);
            let author = actors[a_idx].to_owned();
            let sk = &keys[a_idx];

            let (kind, subject, in_reply_to) = if want_reply && !inserted_ids.is_empty() {
                let (target_id, target_subj) = &inserted_ids[idx % inserted_ids.len()];
                expected_replies += 1;
                (EventKind::Reply, target_subj.clone(), Some(*target_id))
            } else {
                expected_claims += 1;
                (EventKind::Claim, actors[s_idx].to_owned(), None)
            };

            let body = build_body(
                eid,
                kind,
                author.clone(),
                sk,
                subject.clone(),
                in_reply_to,
                vec![0x7au8; stmt_len],
                idx as u64,
                [idx as u8; 32],
                (idx as u64).saturating_add(1000),
            );
            let signed = sign_event(&body, sk);
            prop_assert_eq!(log.append(&reg, &signed.encode()), Ok(eid));
            prop_assert!(log.contains(&eid));
            prop_assert_eq!(log.get(&eid), Some(&signed));

            expected_authors.insert(author);
            expected_subjects.insert(subject.clone());
            inserted_ids.push((eid, subject));
        }

        let summary = log.summary();
        prop_assert_eq!(summary.total_events, inserted_ids.len());
        prop_assert_eq!(summary.claims, expected_claims);
        prop_assert_eq!(summary.replies, expected_replies);
        prop_assert_eq!(summary.claims + summary.replies, summary.total_events);
        prop_assert_eq!(summary.distinct_authors, expected_authors.len());
        prop_assert_eq!(summary.distinct_subjects, expected_subjects.len());

        // Per-subject counts sum to total_events.
        let counted: usize = actors.iter().map(|s| log.count_for_subject(s)).sum();
        prop_assert_eq!(counted, summary.total_events);

        // Every evidence record preserves admission order and carries zero score impact.
        let ev: Vec<_> = log.evidence().collect();
        prop_assert_eq!(ev.len(), inserted_ids.len());
        for (record, (eid, subj)) in ev.iter().zip(inserted_ids.iter()) {
            prop_assert_eq!(record.event_id, *eid);
            prop_assert_eq!(&record.subject, subj);
            prop_assert!(!record.alters_reputation_score());
            prop_assert_eq!(record.reputation_delta(), 0);
        }
    }

    #[test]
    fn decode_arbitrary_bytes_never_panics(
        raw in prop::collection::vec(any::<u8>(), 0..=512),
    ) {
        let _ = SignedEvent::decode(&raw);
    }
}
