//! Property-based tests for `id_sync::federation::slices::b27_claim_log` (Run 156, Refs #10231).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::{BindingError, BindingRegistry};
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, EventBody, EventId, EventKind, MAX_STATEMENT_BYTES,
    SignedEvent, sign_event,
};
use proptest::prelude::*;

fn arb_nonempty_ident() -> impl Strategy<Value = String> {
    "[a-z0-9._-]{1,24}"
}

fn arb_statement() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=128)
}

fn make_claim(
    event_id: EventId,
    author: String,
    key: &SigningKey,
    subject: String,
    statement: Vec<u8>,
    issued_at: u64,
    policy_digest: [u8; 32],
    expires_at: u64,
) -> SignedEvent {
    let body = EventBody {
        event_id,
        kind: EventKind::Claim,
        author,
        author_key: key.verifying_key().to_bytes(),
        subject,
        in_reply_to: None,
        statement,
        issued_at,
        policy_digest,
        expires_at,
    };
    sign_event(&body, key)
}

fn make_reply(
    event_id: EventId,
    target: EventId,
    author: String,
    key: &SigningKey,
    subject: String,
    statement: Vec<u8>,
    issued_at: u64,
    policy_digest: [u8; 32],
    expires_at: u64,
) -> SignedEvent {
    let body = EventBody {
        event_id,
        kind: EventKind::Reply,
        author,
        author_key: key.verifying_key().to_bytes(),
        subject,
        in_reply_to: Some(target),
        statement,
        issued_at,
        policy_digest,
        expires_at,
    };
    sign_event(&body, key)
}

proptest! {
    #[test]
    fn prop_signed_event_wire_roundtrip_and_trailing_bytes_rejected(
        event_id in any::<[u8; 32]>(),
        target_id in any::<[u8; 32]>(),
        is_reply in any::<bool>(),
        seed in any::<[u8; 32]>(),
        author in arb_nonempty_ident(),
        subject in arb_nonempty_ident(),
        statement in arb_statement(),
        issued_at in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        expires_at in any::<u64>(),
        extra in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let signed = if is_reply {
            make_reply(
                event_id,
                target_id,
                author,
                &key,
                subject,
                statement,
                issued_at,
                policy_digest,
                expires_at,
            )
        } else {
            make_claim(
                event_id,
                author,
                &key,
                subject,
                statement,
                issued_at,
                policy_digest,
                expires_at,
            )
        };

        let wire = signed.encode();
        let decoded = SignedEvent::decode(&wire).unwrap();
        prop_assert_eq!(&decoded, &signed);

        let mut extended = wire.clone();
        extended.extend_from_slice(&extra);
        prop_assert_eq!(SignedEvent::decode(&extended), Err(ClaimError::Malformed));

        let truncated = &wire[..wire.len() - 1];
        prop_assert!(SignedEvent::decode(truncated).is_err());
    }

    #[test]
    fn prop_unknown_kind_tag_rejected_with_unknown_kind(
        event_id in any::<[u8; 32]>(),
        seed in any::<[u8; 32]>(),
        bad_tag in any::<u8>().prop_filter("not 1 or 2", |t| *t != 1 && *t != 2),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let signed = make_claim(
            event_id,
            "server-a".to_owned(),
            &key,
            "server-b".to_owned(),
            b"allegation".to_vec(),
            100,
            [3u8; 32],
            200,
        );
        let mut wire = signed.encode();
        let tag_pos = CLAIM_DOMAIN.len() + 32;
        wire[tag_pos] = bad_tag;
        prop_assert_eq!(SignedEvent::decode(&wire), Err(ClaimError::UnknownKind(bad_tag)));
    }

    #[test]
    fn prop_claim_log_append_valid_claim_and_reply_maintains_invariants(
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        author_a in arb_nonempty_ident(),
        author_b in arb_nonempty_ident(),
        subject in arb_nonempty_ident(),
        stmt_a in arb_statement(),
        stmt_b in arb_statement(),
    ) {
        prop_assume!(claim_id != reply_id);
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);

        let mut registry = BindingRegistry::new();
        registry.bind(&author_a, key_a.verifying_key().to_bytes()).unwrap();
        registry.bind(&author_b, key_b.verifying_key().to_bytes()).unwrap();

        let claim = make_claim(
            claim_id,
            author_a.clone(),
            &key_a,
            subject.clone(),
            stmt_a,
            10,
            [1u8; 32],
            1000,
        );
        let reply = make_reply(
            reply_id,
            claim_id,
            author_b.clone(),
            &key_b,
            subject.clone(),
            stmt_b,
            20,
            [2u8; 32],
            2000,
        );

        let mut log = ClaimLog::new();
        prop_assert!(log.is_empty());

        let claim_wire = claim.encode();
        prop_assert_eq!(log.append(&registry, &claim_wire), Ok(claim_id));
        prop_assert_eq!(log.append(&registry, &claim_wire), Err(ClaimError::DuplicateId(claim_id)));

        let reply_wire = reply.encode();
        prop_assert_eq!(log.append(&registry, &reply_wire), Ok(reply_id));

        prop_assert_eq!(log.len(), 2);
        prop_assert!(!log.is_empty());
        prop_assert!(log.contains(&claim_id));
        prop_assert!(log.contains(&reply_id));
        prop_assert_eq!(log.get(&claim_id), Some(&claim));
        prop_assert_eq!(log.get(&reply_id), Some(&reply));
        prop_assert_eq!(log.count_for_subject(&subject), 2);
        prop_assert_eq!(log.replies_to(&claim_id), vec![&reply]);

        let summary = log.summary();
        prop_assert_eq!(summary.total_events, 2);
        prop_assert_eq!(summary.claims, 1);
        prop_assert_eq!(summary.replies, 1);
        prop_assert_eq!(summary.distinct_subjects, 1);
        let expected_authors = if author_a == author_b { 1 } else { 2 };
        prop_assert_eq!(summary.distinct_authors, expected_authors);

        let evidence: Vec<_> = log.evidence().collect();
        prop_assert_eq!(evidence.len(), 2);
        for ev in &evidence {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    #[test]
    fn prop_claim_log_rejects_empty_fields_and_oversized_statements(
        event_id in any::<[u8; 32]>(),
        seed in any::<[u8; 32]>(),
        overflow in 1usize..=256usize,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut registry = BindingRegistry::new();
        registry.bind("author-a", key.verifying_key().to_bytes()).unwrap();

        let mut log = ClaimLog::new();

        let empty_author = make_claim(
            event_id,
            String::new(),
            &key,
            "subject-a".to_owned(),
            b"ok".to_vec(),
            1,
            [0u8; 32],
            2,
        );
        prop_assert_eq!(log.append(&registry, &empty_author.encode()), Err(ClaimError::EmptyAuthor));

        let empty_subject = make_claim(
            event_id,
            "author-a".to_owned(),
            &key,
            String::new(),
            b"ok".to_vec(),
            1,
            [0u8; 32],
            2,
        );
        prop_assert_eq!(log.append(&registry, &empty_subject.encode()), Err(ClaimError::EmptySubject));

        let empty_stmt = make_claim(
            event_id,
            "author-a".to_owned(),
            &key,
            "subject-a".to_owned(),
            Vec::new(),
            1,
            [0u8; 32],
            2,
        );
        prop_assert_eq!(log.append(&registry, &empty_stmt.encode()), Err(ClaimError::EmptyStatement));

        let oversized = make_claim(
            event_id,
            "author-a".to_owned(),
            &key,
            "subject-a".to_owned(),
            vec![b'x'; MAX_STATEMENT_BYTES + overflow],
            1,
            [0u8; 32],
            2,
        );
        prop_assert_eq!(
            log.append(&registry, &oversized.encode()),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + overflow,
                max: MAX_STATEMENT_BYTES,
            })
        );

        let exact_max = make_claim(
            event_id,
            "author-a".to_owned(),
            &key,
            "subject-a".to_owned(),
            vec![b'y'; MAX_STATEMENT_BYTES],
            1,
            [0u8; 32],
            2,
        );
        prop_assert_eq!(log.append(&registry, &exact_max.encode()), Ok(event_id));
    }

    #[test]
    fn prop_claim_log_rejects_unknown_reply_target_and_subject_mismatch(
        claim_id in any::<[u8; 32]>(),
        missing_target in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        seed in any::<[u8; 32]>(),
        subject_a in arb_nonempty_ident(),
        subject_b in arb_nonempty_ident(),
    ) {
        prop_assume!(claim_id != missing_target && claim_id != reply_id);
        prop_assume!(subject_a != subject_b);
        let key = SigningKey::from_bytes(&seed);
        let mut registry = BindingRegistry::new();
        registry.bind("author-a", key.verifying_key().to_bytes()).unwrap();

        let mut log = ClaimLog::new();
        let claim = make_claim(
            claim_id,
            "author-a".to_owned(),
            &key,
            subject_a.clone(),
            b"claim".to_vec(),
            1,
            [0u8; 32],
            2,
        );
        log.append(&registry, &claim.encode()).unwrap();

        let orphan_reply = make_reply(
            reply_id,
            missing_target,
            "author-a".to_owned(),
            &key,
            subject_a.clone(),
            b"reply".to_vec(),
            2,
            [0u8; 32],
            3,
        );
        prop_assert_eq!(
            log.append(&registry, &orphan_reply.encode()),
            Err(ClaimError::UnknownTarget(missing_target))
        );

        let wrong_subject_reply = make_reply(
            reply_id,
            claim_id,
            "author-a".to_owned(),
            &key,
            subject_b.clone(),
            b"reply".to_vec(),
            2,
            [0u8; 32],
            3,
        );
        prop_assert_eq!(
            log.append(&registry, &wrong_subject_reply.encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: subject_a,
                reply_subject: subject_b,
            })
        );
    }

    #[test]
    fn prop_claim_log_enforces_b05_binding_before_signature(
        event_id in any::<[u8; 32]>(),
        seed_bound in any::<[u8; 32]>(),
        seed_unbound in any::<[u8; 32]>(),
        sig_byte_idx in 0usize..64usize,
    ) {
        prop_assume!(seed_bound != seed_unbound);
        let key_bound = SigningKey::from_bytes(&seed_bound);
        let key_unbound = SigningKey::from_bytes(&seed_unbound);

        let mut registry = BindingRegistry::new();
        registry
            .bind("alice", key_bound.verifying_key().to_bytes())
            .unwrap();

        let mut log = ClaimLog::new();

        // Unbound key fails with identity failure before crypto check
        let unbound_ev = make_claim(
            event_id,
            "alice".to_owned(),
            &key_unbound,
            "bob".to_owned(),
            b"hello".to_vec(),
            1,
            [0u8; 32],
            2,
        );
        match log.append(&registry, &unbound_ev.encode()) {
            Err(ClaimError::Binding(err)) => prop_assert!(err.is_identity_failure()),
            other => prop_assert!(false, "expected identity binding failure, got {other:?}"),
        }

        // Bound key with corrupted signature fails with BadSignature
        let mut bad_sig_ev = make_claim(
            event_id,
            "alice".to_owned(),
            &key_bound,
            "bob".to_owned(),
            b"hello".to_vec(),
            1,
            [0u8; 32],
            2,
        );
        bad_sig_ev.signature[sig_byte_idx] ^= 0xff;
        prop_assert_eq!(
            log.append(&registry, &bad_sig_ev.encode()),
            Err(ClaimError::Binding(BindingError::BadSignature))
        );
    }
}
