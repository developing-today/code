//! Property-based tests for `federation::slices::b27_claim_log`.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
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
    policy_digest: [u8; 32],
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
        policy_digest,
        expires_at,
    }
}

proptest! {
    #[test]
    fn signed_event_wire_roundtrip_and_corruption_rejection(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        target_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        is_reply in any::<bool>(),
        statement in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in any::<u64>(),
        expires_at in any::<u64>(),
        extra_byte in any::<u8>(),
        bad_tag in 3u8..=255u8,
    ) {
        let signing = SigningKey::from_bytes(&seed);
        let pubkey = signing.verifying_key().to_bytes();
        let (kind, in_reply_to) = if is_reply {
            (EventKind::Reply, Some(target_id))
        } else {
            (EventKind::Claim, None)
        };
        let body = make_body(
            event_id,
            kind,
            "alice",
            pubkey,
            "peer-subject",
            in_reply_to,
            statement,
            issued_at,
            policy_digest,
            expires_at,
        );
        let signed = sign_event(&body, &signing);
        let wire = signed.encode();

        let decoded = SignedEvent::decode(&wire);
        prop_assert_eq!(decoded, Ok(signed));

        let mut with_trailing = wire.clone();
        with_trailing.push(extra_byte);
        prop_assert_eq!(SignedEvent::decode(&with_trailing), Err(ClaimError::Malformed));

        let mut with_bad_tag = wire;
        let tag_offset = CLAIM_DOMAIN.len() + 32;
        with_bad_tag[tag_offset] = bad_tag;
        prop_assert_eq!(
            SignedEvent::decode(&with_bad_tag),
            Err(ClaimError::UnknownKind(bad_tag))
        );
    }

    #[test]
    fn claim_log_append_enforces_binding_replies_duplicates_and_size_bounds(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        missing_target in any::<[u8; 32]>(),
        statement in prop::collection::vec(1u8..=126u8, 1..48),
        extra_over_limit in 1usize..64usize,
    ) {
        prop_assume!(claim_id != reply_id);
        prop_assume!(missing_target != claim_id);
        prop_assume!(missing_target != reply_id);

        let signing_a = SigningKey::from_bytes(&seed_a);
        let pub_a = signing_a.verifying_key().to_bytes();
        let signing_b = SigningKey::from_bytes(&seed_b);
        let pub_b = signing_b.verifying_key().to_bytes();

        let mut registry = BindingRegistry::new();
        let bind_a = registry.bind("author-a", pub_a);
        prop_assert!(bind_a.is_ok());

        let mut log = ClaimLog::new();

        // Oversized statement is rejected before signature check.
        let big_body = make_body(
            claim_id,
            EventKind::Claim,
            "author-a",
            pub_a,
            "subj-1",
            None,
            vec![b'x'; MAX_STATEMENT_BYTES + extra_over_limit],
            10,
            [1u8; 32],
            100,
        );
        let big_wire = sign_event(&big_body, &signing_a).encode();
        prop_assert_eq!(
            log.append(&registry, &big_wire),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + extra_over_limit,
                max: MAX_STATEMENT_BYTES,
            })
        );

        // Unbound author key is rejected with Binding error.
        let unbound_body = make_body(
            claim_id,
            EventKind::Claim,
            "author-b",
            pub_b,
            "subj-1",
            None,
            statement.clone(),
            10,
            [1u8; 32],
            100,
        );
        let unbound_wire = sign_event(&unbound_body, &signing_b).encode();
        prop_assert!(matches!(
            log.append(&registry, &unbound_wire),
            Err(ClaimError::Binding(_))
        ));

        // Valid bound claim is admitted.
        let claim_body = make_body(
            claim_id,
            EventKind::Claim,
            "author-a",
            pub_a,
            "subj-1",
            None,
            statement.clone(),
            10,
            [1u8; 32],
            100,
        );
        let claim_wire = sign_event(&claim_body, &signing_a).encode();
        prop_assert_eq!(log.append(&registry, &claim_wire), Ok(claim_id));
        prop_assert_eq!(log.append(&registry, &claim_wire), Err(ClaimError::DuplicateId(claim_id)));

        // Reply to unknown target fails.
        let unknown_reply = make_body(
            reply_id,
            EventKind::Reply,
            "author-a",
            pub_a,
            "subj-1",
            Some(missing_target),
            statement.clone(),
            11,
            [1u8; 32],
            100,
        );
        prop_assert_eq!(
            log.append(&registry, &sign_event(&unknown_reply, &signing_a).encode()),
            Err(ClaimError::UnknownTarget(missing_target))
        );

        // Reply with mismatched subject fails.
        let wrong_subject_reply = make_body(
            reply_id,
            EventKind::Reply,
            "author-a",
            pub_a,
            "subj-other",
            Some(claim_id),
            statement.clone(),
            11,
            [1u8; 32],
            100,
        );
        prop_assert_eq!(
            log.append(&registry, &sign_event(&wrong_subject_reply, &signing_a).encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: String::from("subj-1"),
                reply_subject: String::from("subj-other"),
            })
        );

        // Matching reply succeeds and is indexed under replies_to.
        let valid_reply = make_body(
            reply_id,
            EventKind::Reply,
            "author-a",
            pub_a,
            "subj-1",
            Some(claim_id),
            statement,
            12,
            [1u8; 32],
            100,
        );
        prop_assert_eq!(
            log.append(&registry, &sign_event(&valid_reply, &signing_a).encode()),
            Ok(reply_id)
        );
        prop_assert_eq!(log.replies_to(&claim_id).len(), 1);
        prop_assert_eq!(log.count_for_subject("subj-1"), 2);
    }

    #[test]
    fn evidence_is_strictly_non_scoring_and_summary_conserves_counts(
        claim_count in 1usize..6usize,
        replies_per_claim in 0usize..3usize,
        subject_mod in 1usize..4usize,
    ) {
        let mut registry = BindingRegistry::new();
        let signing = SigningKey::from_bytes(&[42u8; 32]);
        let pubkey = signing.verifying_key().to_bytes();
        let bind_res = registry.bind("auditor", pubkey);
        prop_assert!(bind_res.is_ok());

        let mut log = ClaimLog::new();
        let mut expected_subjects = BTreeSet::new();
        let mut next_id: u64 = 1;

        for c in 0..claim_count {
            let subject = format!("subj-{}", c % subject_mod);
            expected_subjects.insert(subject.clone());
            let mut claim_id = [0u8; 32];
            claim_id[..8].copy_from_slice(&next_id.to_be_bytes());
            next_id += 1;

            let claim_body = make_body(
                claim_id,
                EventKind::Claim,
                "auditor",
                pubkey,
                &subject,
                None,
                b"observed".to_vec(),
                100 + next_id,
                [7u8; 32],
                999,
            );
            let appended = log.append(&registry, &sign_event(&claim_body, &signing).encode());
            prop_assert_eq!(appended, Ok(claim_id));

            for _ in 0..replies_per_claim {
                let mut reply_id = [0u8; 32];
                reply_id[..8].copy_from_slice(&next_id.to_be_bytes());
                next_id += 1;

                let reply_body = make_body(
                    reply_id,
                    EventKind::Reply,
                    "auditor",
                    pubkey,
                    &subject,
                    Some(claim_id),
                    b"clarified".to_vec(),
                    100 + next_id,
                    [7u8; 32],
                    999,
                );
                let reply_appended =
                    log.append(&registry, &sign_event(&reply_body, &signing).encode());
                prop_assert_eq!(reply_appended, Ok(reply_id));
            }
        }

        let summary = log.summary();
        let expected_replies = claim_count * replies_per_claim;
        prop_assert_eq!(summary.claims, claim_count);
        prop_assert_eq!(summary.replies, expected_replies);
        prop_assert_eq!(summary.total_events, claim_count + expected_replies);
        prop_assert_eq!(summary.distinct_authors, 1);
        prop_assert_eq!(summary.distinct_subjects, expected_subjects.len());
        prop_assert_eq!(log.len(), summary.total_events);
        prop_assert!(!log.is_empty());

        let evidence_items: Vec<_> = log.evidence().collect();
        prop_assert_eq!(evidence_items.len(), summary.total_events);
        for ev in evidence_items {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }
}
