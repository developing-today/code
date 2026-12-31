//! Property-based tests for [`id_sync::federation::slices::b27_claim_log`].
//!
//! Covers [`SignedEvent`] wire encode/decode round-trips and malformed/unknown-tag
//! rejection, [`ClaimLog::append`] field-bound and B05 binding-before-cryptography
//! validation, reply threading (unknown target, subject mismatch, and replies to
//! replies), duplicate-id idempotency/rejection without mutation, and
//! [`ClaimLog::summary`] plus [`Evidence`] zero-reputation-delta invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::{BindingError, BindingRegistry};
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent,
    sign_event,
};
use proptest::prelude::*;

fn make_body(
    event_id: [u8; 32],
    kind: EventKind,
    author: &str,
    author_key: [u8; 32],
    subject: &str,
    in_reply_to: Option<[u8; 32]>,
    statement: Vec<u8>,
    issued_at: u64,
    expires_at: u64,
) -> EventBody {
    EventBody {
        event_id,
        kind,
        author: author.to_owned(),
        author_key,
        subject: subject.to_owned(),
        in_reply_to,
        statement,
        issued_at,
        policy_digest: [0x42; 32],
        expires_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn signed_event_wire_roundtrip_and_malformed_rejection(
        author_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        target_id in any::<[u8; 32]>(),
        is_reply in any::<bool>(),
        statement in prop::collection::vec(any::<u8>(), 1..=128),
        issued_at in 1_u64..=100_000_u64,
        ttl in 1_u64..=50_000_u64,
        bad_tag in 3_u8..=255_u8,
    ) {
        let sk = SigningKey::from_bytes(&author_seed);
        let (kind, in_reply_to) = if is_reply {
            (EventKind::Reply, Some(target_id))
        } else {
            (EventKind::Claim, None)
        };
        let body = make_body(
            event_id,
            kind,
            "server-a",
            sk.verifying_key().to_bytes(),
            "server-b",
            in_reply_to,
            statement,
            issued_at,
            issued_at + ttl,
        );
        let signed = sign_event(&body, &sk);
        let wire = signed.encode();

        // Exact round-trip
        prop_assert_eq!(SignedEvent::decode(&wire), Ok(signed));

        // Trailing byte must fail as Malformed
        let mut with_trailing = wire.clone();
        with_trailing.push(0x00);
        prop_assert_eq!(SignedEvent::decode(&with_trailing), Err(ClaimError::Malformed));

        // Truncation must fail as Malformed
        prop_assert_eq!(
            SignedEvent::decode(&wire[..wire.len() - 1]),
            Err(ClaimError::Malformed)
        );

        // Corrupted domain prefix must fail as Malformed
        let mut bad_domain = wire.clone();
        bad_domain[0] ^= 0xff;
        prop_assert_eq!(SignedEvent::decode(&bad_domain), Err(ClaimError::Malformed));

        // Unknown kind tag right after CLAIM_DOMAIN + event_id must fail as UnknownKind
        let mut bad_kind = wire;
        bad_kind[CLAIM_DOMAIN.len() + 32] = bad_tag;
        prop_assert_eq!(SignedEvent::decode(&bad_kind), Err(ClaimError::UnknownKind(bad_tag)));
    }

    #[test]
    fn append_enforces_field_bounds_and_binding_before_cryptography(
        author_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        fill_byte in any::<u8>(),
    ) {
        prop_assume!(event_id != reply_id);

        let sk = SigningKey::from_bytes(&author_seed);
        let vk = sk.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        let mut log = ClaimLog::new();

        // Empty author
        let empty_author = sign_event(
            &make_body(event_id, EventKind::Claim, "", vk, "srv-b", None, vec![1], 10, 100),
            &sk,
        );
        prop_assert_eq!(log.append(&registry, &empty_author.encode()), Err(ClaimError::EmptyAuthor));

        // Empty subject
        let empty_subject = sign_event(
            &make_body(event_id, EventKind::Claim, "srv-a", vk, "", None, vec![1], 10, 100),
            &sk,
        );
        prop_assert_eq!(log.append(&registry, &empty_subject.encode()), Err(ClaimError::EmptySubject));

        // Empty statement
        let empty_stmt = sign_event(
            &make_body(event_id, EventKind::Claim, "srv-a", vk, "srv-b", None, vec![], 10, 100),
            &sk,
        );
        prop_assert_eq!(log.append(&registry, &empty_stmt.encode()), Err(ClaimError::EmptyStatement));

        // Oversized statement (> MAX_STATEMENT_BYTES)
        let too_large = sign_event(
            &make_body(
                event_id,
                EventKind::Claim,
                "srv-a",
                vk,
                "srv-b",
                None,
                vec![fill_byte; MAX_STATEMENT_BYTES + 1],
                10,
                100,
            ),
            &sk,
        );
        prop_assert_eq!(
            log.append(&registry, &too_large.encode()),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + 1,
                max: MAX_STATEMENT_BYTES,
            })
        );

        // Unbound key fails with Binding(UnboundKey) even with a valid signature:
        // verify_bound_signature resolves the key first, so an empty registry
        // yields UnboundKey, not UnknownIdentity (b05 check order).
        let max_claim = sign_event(
            &make_body(
                event_id,
                EventKind::Claim,
                "srv-a",
                vk,
                "srv-b",
                None,
                vec![fill_byte; MAX_STATEMENT_BYTES],
                10,
                100,
            ),
            &sk,
        );
        prop_assert!(matches!(
            log.append(&registry, &max_claim.encode()),
            Err(ClaimError::Binding(BindingError::UnboundKey { .. }))
        ), "unbound key fails with UnboundKey");

        // Bind identity, then verify tampered signature fails with BadSignature
        registry.bind("srv-a", vk).expect("bind srv-a");
        let mut bad_sig = max_claim.clone();
        bad_sig.signature[0] ^= 0x80;
        prop_assert_eq!(
            log.append(&registry, &bad_sig.encode()),
            Err(ClaimError::Binding(BindingError::BadSignature))
        );

        // Exact MAX_STATEMENT_BYTES succeeds for both claim and reply
        prop_assert_eq!(log.append(&registry, &max_claim.encode()), Ok(event_id));
        let max_reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                "srv-a",
                vk,
                "srv-b",
                Some(event_id),
                vec![fill_byte ^ 0x01; MAX_STATEMENT_BYTES],
                11,
                100,
            ),
            &sk,
        );
        prop_assert_eq!(log.append(&registry, &max_reply.encode()), Ok(reply_id));
        prop_assert_eq!(log.len(), 2);
    }

    #[test]
    fn reply_threading_enforces_known_target_same_subject_and_allows_corrections(
        accuser_seed in any::<[u8; 32]>(),
        accused_seed in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        correction_id in any::<[u8; 32]>(),
        missing_id in any::<[u8; 32]>(),
    ) {
        prop_assume!(accuser_seed != accused_seed);
        prop_assume!(
            claim_id != reply_id
                && claim_id != correction_id
                && reply_id != correction_id
                && missing_id != claim_id
                && missing_id != reply_id
                && missing_id != correction_id
        );

        let accuser_sk = SigningKey::from_bytes(&accuser_seed);
        let accused_sk = SigningKey::from_bytes(&accused_seed);
        let mut registry = BindingRegistry::new();
        registry.bind("srv-accuser", accuser_sk.verifying_key().to_bytes()).expect("bind accuser");
        registry.bind("srv-accused", accused_sk.verifying_key().to_bytes()).expect("bind accused");

        let mut log = ClaimLog::new();

        // Reply before target exists -> UnknownTarget
        let orphan_reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                "srv-accused",
                accused_sk.verifying_key().to_bytes(),
                "srv-accused",
                Some(missing_id),
                b"orphan".to_vec(),
                20,
                200,
            ),
            &accused_sk,
        );
        prop_assert_eq!(
            log.append(&registry, &orphan_reply.encode()),
            Err(ClaimError::UnknownTarget(missing_id))
        );

        // Append original claim
        let claim = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                "srv-accuser",
                accuser_sk.verifying_key().to_bytes(),
                "srv-accused",
                None,
                b"allegation".to_vec(),
                10,
                200,
            ),
            &accuser_sk,
        );
        prop_assert_eq!(log.append(&registry, &claim.encode()), Ok(claim_id));

        // Reply with wrong subject -> SubjectMismatch
        let wrong_subject_reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                "srv-accused",
                accused_sk.verifying_key().to_bytes(),
                "srv-other",
                Some(claim_id),
                b"wrong subject".to_vec(),
                20,
                200,
            ),
            &accused_sk,
        );
        prop_assert_eq!(
            log.append(&registry, &wrong_subject_reply.encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: "srv-accused".to_owned(),
                reply_subject: "srv-other".to_owned(),
            })
        );

        // Valid reply from accused naming the same subject succeeds
        let reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                "srv-accused",
                accused_sk.verifying_key().to_bytes(),
                "srv-accused",
                Some(claim_id),
                b"rebuttal".to_vec(),
                20,
                200,
            ),
            &accused_sk,
        );
        prop_assert_eq!(log.append(&registry, &reply.encode()), Ok(reply_id));

        // Correction reply targeting the first reply also succeeds
        let correction = sign_event(
            &make_body(
                correction_id,
                EventKind::Reply,
                "srv-accused",
                accused_sk.verifying_key().to_bytes(),
                "srv-accused",
                Some(reply_id),
                b"correction".to_vec(),
                30,
                200,
            ),
            &accused_sk,
        );
        prop_assert_eq!(log.append(&registry, &correction.encode()), Ok(correction_id));

        prop_assert_eq!(log.replies_to(&claim_id).len(), 1);
        prop_assert_eq!(log.replies_to(&claim_id)[0].body.event_id, reply_id);
        prop_assert_eq!(log.replies_to(&reply_id).len(), 1);
        prop_assert_eq!(log.replies_to(&reply_id)[0].body.event_id, correction_id);
        prop_assert_eq!(log.count_for_subject("srv-accused"), 3);
    }

    #[test]
    fn duplicate_event_id_is_rejected_without_mutating_log(
        author_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        stmt1 in prop::collection::vec(any::<u8>(), 1..=32),
        stmt2 in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let sk = SigningKey::from_bytes(&author_seed);
        let mut registry = BindingRegistry::new();
        registry.bind("srv-a", sk.verifying_key().to_bytes()).expect("bind");

        let mut log = ClaimLog::new();
        let first = sign_event(
            &make_body(event_id, EventKind::Claim, "srv-a", sk.verifying_key().to_bytes(), "srv-b", None, stmt1.clone(), 10, 100),
            &sk,
        );
        let second = sign_event(
            &make_body(event_id, EventKind::Claim, "srv-a", sk.verifying_key().to_bytes(), "srv-c", None, stmt2, 20, 200),
            &sk,
        );

        prop_assert_eq!(log.append(&registry, &first.encode()), Ok(event_id));
        prop_assert_eq!(log.append(&registry, &second.encode()), Err(ClaimError::DuplicateId(event_id)));
        prop_assert_eq!(log.len(), 1);
        prop_assert_eq!(log.get(&event_id).expect("stored").body.statement.as_slice(), stmt1.as_slice());
    }

    #[test]
    fn summary_and_evidence_invariants_hold_with_zero_reputation_delta(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        claim_specs in prop::collection::vec((any::<bool>(), 0_u8..=2_u8, any::<bool>()), 1..=10),
    ) {
        prop_assume!(seed_a != seed_b);

        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_b = SigningKey::from_bytes(&seed_b);
        let mut registry = BindingRegistry::new();
        registry.bind("author-a", sk_a.verifying_key().to_bytes()).expect("bind a");
        registry.bind("author-b", sk_b.verifying_key().to_bytes()).expect("bind b");

        let mut log = ClaimLog::new();
        let mut expected_claims = 0usize;
        let mut expected_replies = 0usize;
        let mut authors = BTreeSet::new();
        let mut subjects = BTreeSet::new();
        let mut next_id = 1_u8;

        for (use_b, subj_idx, add_reply) in claim_specs {
            let (author, sk) = if use_b { ("author-b", &sk_b) } else { ("author-a", &sk_a) };
            let subject = format!("subj-{subj_idx}");
            let cid = [next_id; 32];
            next_id = next_id.wrapping_add(1);

            let claim = sign_event(
                &make_body(cid, EventKind::Claim, author, sk.verifying_key().to_bytes(), &subject, None, vec![next_id], 10, 500),
                sk,
            );
            log.append(&registry, &claim.encode()).expect("append claim");
            expected_claims += 1;
            authors.insert(author.to_owned());
            subjects.insert(subject.clone());

            if add_reply {
                let rid = [next_id; 32];
                next_id = next_id.wrapping_add(1);
                let reply = sign_event(
                    &make_body(rid, EventKind::Reply, author, sk.verifying_key().to_bytes(), &subject, Some(cid), vec![next_id], 11, 500),
                    sk,
                );
                log.append(&registry, &reply.encode()).expect("append reply");
                expected_replies += 1;
            }
        }

        let summary = log.summary();
        prop_assert_eq!(summary.total_events, log.len());
        prop_assert_eq!(summary.claims, expected_claims);
        prop_assert_eq!(summary.replies, expected_replies);
        prop_assert_eq!(summary.claims + summary.replies, summary.total_events);
        prop_assert_eq!(summary.distinct_authors, authors.len());
        prop_assert_eq!(summary.distinct_subjects, subjects.len());

        let evidence: Vec<_> = log.evidence().collect();
        prop_assert_eq!(evidence.len(), log.len());
        for ev in evidence {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }
}
