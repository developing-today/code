//! Property-based invariants for `federation::slices::b27_claim_log`.
//!
//! Covers canonical `SignedEvent` wire encode/decode round-trips for claims
//! and replies, B05 signer-binding verification, right-of-reply and correction
//! chain admission, equal `MAX_STATEMENT_BYTES` bounds, `Evidence` non-verdict
//! invariants (`alters_reputation_score == false`, `reputation_delta == 0`),
//! `ClaimLogSummary` telemetry, and all `ClaimError` rejection paths.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent,
    sign_event,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn claim_reply_round_trip_append_and_evidence_invariants(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        id_claim in any::<[u8; 32]>(),
        id_reply in any::<[u8; 32]>(),
        id_corr in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        stmt_claim in prop::collection::vec(any::<u8>(), 1..128),
        stmt_reply in prop::collection::vec(any::<u8>(), 1..128),
        stmt_corr in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 1u64..100_000,
        ttl in 1u64..10_000,
    ) {
        prop_assume!(id_claim != id_reply && id_reply != id_corr && id_claim != id_corr);

        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_b = SigningKey::from_bytes(&seed_b);
        let vk_a = sk_a.verifying_key().to_bytes();
        let vk_b = sk_b.verifying_key().to_bytes();
        prop_assume!(vk_a != vk_b);

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("server-x", vk_a).is_ok());
        prop_assert!(registry.bind("server-y", vk_b).is_ok());

        let claim_body = EventBody {
            event_id: id_claim,
            kind: EventKind::Claim,
            author: "server-x".to_owned(),
            author_key: vk_a,
            subject: "server-y".to_owned(),
            in_reply_to: None,
            statement: stmt_claim,
            issued_at,
            policy_digest,
            expires_at: issued_at.saturating_add(ttl),
        };
        let signed_claim = sign_event(&claim_body, &sk_a);
        let wire_claim = signed_claim.encode();
        prop_assert!(wire_claim.starts_with(CLAIM_DOMAIN));
        prop_assert_eq!(SignedEvent::decode(&wire_claim), Ok(signed_claim.clone()));

        let reply_body = EventBody {
            event_id: id_reply,
            kind: EventKind::Reply,
            author: "server-y".to_owned(),
            author_key: vk_b,
            subject: "server-y".to_owned(),
            in_reply_to: Some(id_claim),
            statement: stmt_reply,
            issued_at: issued_at.saturating_add(1),
            policy_digest,
            expires_at: issued_at.saturating_add(ttl),
        };
        let signed_reply = sign_event(&reply_body, &sk_b);
        let wire_reply = signed_reply.encode();
        prop_assert_eq!(SignedEvent::decode(&wire_reply), Ok(signed_reply));

        // Correction reply targeting the reply itself (same subject).
        let corr_body = EventBody {
            event_id: id_corr,
            kind: EventKind::Reply,
            author: "server-x".to_owned(),
            author_key: vk_a,
            subject: "server-y".to_owned(),
            in_reply_to: Some(id_reply),
            statement: stmt_corr,
            issued_at: issued_at.saturating_add(2),
            policy_digest,
            expires_at: issued_at.saturating_add(ttl),
        };
        let signed_corr = sign_event(&corr_body, &sk_a);
        let wire_corr = signed_corr.encode();

        let mut log = ClaimLog::new();
        prop_assert!(log.is_empty());
        prop_assert_eq!(log.append(&registry, &wire_claim), Ok(id_claim));
        prop_assert_eq!(log.append(&registry, &wire_reply), Ok(id_reply));
        prop_assert_eq!(log.append(&registry, &wire_corr), Ok(id_corr));
        prop_assert_eq!(log.len(), 3);
        prop_assert!(!log.is_empty());
        prop_assert!(log.contains(&id_claim));
        prop_assert_eq!(log.get(&id_claim), Some(&signed_claim));
        prop_assert_eq!(log.count_for_subject("server-y"), 3);
        prop_assert_eq!(log.replies_to(&id_claim).len(), 1);
        prop_assert_eq!(log.replies_to(&id_reply).len(), 1);
        prop_assert_eq!(log.iter().count(), 3);

        // Duplicate event id is rejected.
        prop_assert_eq!(
            log.append(&registry, &wire_claim),
            Err(ClaimError::DuplicateId(id_claim))
        );

        // Every evidence record is non-verdict (zero score movement).
        let evidence_list: Vec<_> = log.evidence().collect();
        prop_assert_eq!(evidence_list.len(), 3);
        for ev in &evidence_list {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }

        let summary = log.summary();
        prop_assert_eq!(summary.total_events, 3);
        prop_assert_eq!(summary.claims, 1);
        prop_assert_eq!(summary.replies, 2);
        prop_assert_eq!(summary.distinct_authors, 2);
        prop_assert_eq!(summary.distinct_subjects, 1);
    }

    #[test]
    fn claim_log_validation_and_wire_rejection_paths(
        seed in any::<[u8; 32]>(),
        id_claim in any::<[u8; 32]>(),
        id_reply in any::<[u8; 32]>(),
        unknown_id in any::<[u8; 32]>(),
        bad_tag in 3u8..=255u8,
    ) {
        prop_assume!(id_claim != id_reply && id_claim != unknown_id && id_reply != unknown_id);

        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("server-x", vk).is_ok());

        let base = EventBody {
            event_id: id_claim,
            kind: EventKind::Claim,
            author: "server-x".to_owned(),
            author_key: vk,
            subject: "server-y".to_owned(),
            in_reply_to: None,
            statement: b"evidence".to_vec(),
            issued_at: 10,
            policy_digest: [0u8; 32],
            expires_at: 100,
        };

        let mut log = ClaimLog::new();

        // Empty author, subject, statement
        let mut bad = base.clone();
        bad.author = String::new();
        prop_assert_eq!(
            log.append(&registry, &sign_event(&bad, &sk).encode()),
            Err(ClaimError::EmptyAuthor)
        );

        let mut bad = base.clone();
        bad.subject = String::new();
        prop_assert_eq!(
            log.append(&registry, &sign_event(&bad, &sk).encode()),
            Err(ClaimError::EmptySubject)
        );

        let mut bad = base.clone();
        bad.statement = Vec::new();
        prop_assert_eq!(
            log.append(&registry, &sign_event(&bad, &sk).encode()),
            Err(ClaimError::EmptyStatement)
        );

        // Oversized statement
        let mut big = base.clone();
        big.statement = vec![b'a'; MAX_STATEMENT_BYTES + 1];
        prop_assert_eq!(
            log.append(&registry, &sign_event(&big, &sk).encode()),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + 1,
                max: MAX_STATEMENT_BYTES,
            })
        );

        // Reply to unknown target
        let reply_unknown = EventBody {
            event_id: id_reply,
            kind: EventKind::Reply,
            in_reply_to: Some(unknown_id),
            ..base.clone()
        };
        prop_assert_eq!(
            log.append(&registry, &sign_event(&reply_unknown, &sk).encode()),
            Err(ClaimError::UnknownTarget(unknown_id))
        );

        // Admit base claim, then test subject mismatch on reply
        let valid_wire = sign_event(&base, &sk).encode();
        prop_assert_eq!(log.append(&registry, &valid_wire), Ok(id_claim));

        let reply_wrong_subj = EventBody {
            event_id: id_reply,
            kind: EventKind::Reply,
            subject: "server-z".to_owned(),
            in_reply_to: Some(id_claim),
            ..base
        };
        prop_assert_eq!(
            log.append(&registry, &sign_event(&reply_wrong_subj, &sk).encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: "server-y".to_owned(),
                reply_subject: "server-z".to_owned(),
            })
        );

        // Wire corruption: trailing byte, truncated, unknown kind tag
        let mut trailing = valid_wire.clone();
        trailing.push(0);
        prop_assert_eq!(SignedEvent::decode(&trailing), Err(ClaimError::Malformed));

        let truncated = &valid_wire[..valid_wire.len().saturating_sub(1)];
        prop_assert_eq!(SignedEvent::decode(truncated), Err(ClaimError::Malformed));

        // Kind tag sits at CLAIM_DOMAIN.len() (20) + event_id (32) = index 52.
        let mut bad_kind = valid_wire;
        bad_kind[CLAIM_DOMAIN.len() + 32] = bad_tag;
        prop_assert_eq!(
            SignedEvent::decode(&bad_kind),
            Err(ClaimError::UnknownKind(bad_tag))
        );
    }
}

#[test]
fn event_kind_labels_and_max_statement_boundary() {
    let names: Vec<&str> = EventKind::ALL.iter().map(|k| k.as_str()).collect();
    assert_eq!(names, vec!["claim", "reply"]);

    let sk = SigningKey::from_bytes(&[3u8; 32]);
    let vk = sk.verifying_key().to_bytes();
    let mut registry = BindingRegistry::new();
    assert!(registry.bind("srv-a", vk).is_ok());

    let exact_max = EventBody {
        event_id: [9u8; 32],
        kind: EventKind::Claim,
        author: "srv-a".to_owned(),
        author_key: vk,
        subject: "srv-b".to_owned(),
        in_reply_to: None,
        statement: vec![b'x'; MAX_STATEMENT_BYTES],
        issued_at: 1,
        policy_digest: [0u8; 32],
        expires_at: 2,
    };
    let mut log = ClaimLog::new();
    assert_eq!(
        log.append(&registry, &sign_event(&exact_max, &sk).encode()),
        Ok([9u8; 32])
    );
}
