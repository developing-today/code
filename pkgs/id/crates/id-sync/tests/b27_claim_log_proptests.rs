//! Property-based tests for `id_sync::federation::slices::b27_claim_log` (#10231, #4406).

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
    author: String,
    author_key: [u8; 32],
    subject: String,
    in_reply_to: Option<[u8; 32]>,
    statement: Vec<u8>,
    issued_at: u64,
    policy_digest: [u8; 32],
    expires_at: u64,
) -> EventBody {
    EventBody {
        event_id,
        kind,
        author,
        author_key,
        subject,
        in_reply_to,
        statement,
        issued_at,
        policy_digest,
        expires_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn signed_event_encode_decode_roundtrip_and_unknown_kind_rejection(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        reply_target in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        author in "[a-z][a-z0-9-]{1,12}",
        subject in "[a-z][a-z0-9-]{1,12}",
        statement in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in any::<u64>(),
        expires_at in any::<u64>(),
        is_reply in any::<bool>(),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
        bad_tag in any::<u8>().prop_filter("outside valid tags 1..=2", |t| !matches!(t, 1 | 2)),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let (kind, in_reply_to) = if is_reply {
            (EventKind::Reply, Some(reply_target))
        } else {
            (EventKind::Claim, None)
        };
        let body = make_body(
            event_id,
            kind,
            author,
            key.verifying_key().to_bytes(),
            subject,
            in_reply_to,
            statement,
            issued_at,
            policy_digest,
            expires_at,
        );
        let signed = sign_event(&body, &key);
        let wire = signed.encode();

        let Ok(decoded) = SignedEvent::decode(&wire) else {
            return Err(TestCaseError::fail("decode should round-trip valid SignedEvent"));
        };
        prop_assert_eq!(decoded, signed);

        let mut with_trailing = wire.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(SignedEvent::decode(&with_trailing), Err(ClaimError::Malformed));

        let truncated = &wire[..wire.len().saturating_sub(1)];
        prop_assert_eq!(SignedEvent::decode(truncated), Err(ClaimError::Malformed));

        let mut bad_kind_wire = wire;
        let tag_offset = CLAIM_DOMAIN.len().saturating_add(32);
        let Some(slot) = bad_kind_wire.get_mut(tag_offset) else {
            return Err(TestCaseError::fail("wire shorter than header"));
        };
        *slot = bad_tag;
        prop_assert_eq!(SignedEvent::decode(&bad_kind_wire), Err(ClaimError::UnknownKind(bad_tag)));
    }

    #[test]
    fn claim_log_append_reply_right_evidence_and_summary_invariants(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        claim_stmt in prop::collection::vec(any::<u8>(), 1..128),
        reply_stmt in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        prop_assume!(seed_a != seed_b);
        prop_assume!(claim_id != reply_id);

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let mut registry = BindingRegistry::new();
        if registry.bind("server-x", key_a.verifying_key().to_bytes()).is_err() {
            return Err(TestCaseError::fail("failed to bind server-x"));
        }
        if registry.bind("server-y", key_b.verifying_key().to_bytes()).is_err() {
            return Err(TestCaseError::fail("failed to bind server-y"));
        }

        let claim = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                String::from("server-x"),
                key_a.verifying_key().to_bytes(),
                String::from("server-y"),
                None,
                claim_stmt,
                100,
                policy_digest,
                500,
            ),
            &key_a,
        );
        let reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                String::from("server-y"),
                key_b.verifying_key().to_bytes(),
                String::from("server-y"),
                Some(claim_id),
                reply_stmt,
                110,
                policy_digest,
                500,
            ),
            &key_b,
        );

        let mut log = ClaimLog::new();
        prop_assert!(log.is_empty());

        // Reply before its target claim exists is refused with UnknownTarget.
        prop_assert_eq!(log.append(&registry, &reply.encode()), Err(ClaimError::UnknownTarget(claim_id)));

        // Appending the claim succeeds; re-appending the same event_id fails with DuplicateId.
        prop_assert_eq!(log.append(&registry, &claim.encode()), Ok(claim_id));
        prop_assert_eq!(log.append(&registry, &claim.encode()), Err(ClaimError::DuplicateId(claim_id)));
        prop_assert!(log.contains(&claim_id));

        // Reply naming a mismatched subject is refused with SubjectMismatch.
        let wrong_subject_reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                String::from("server-y"),
                key_b.verifying_key().to_bytes(),
                String::from("server-z"),
                Some(claim_id),
                vec![42],
                115,
                policy_digest,
                500,
            ),
            &key_b,
        );
        prop_assert_eq!(
            log.append(&registry, &wrong_subject_reply.encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: String::from("server-y"),
                reply_subject: String::from("server-z"),
            })
        );

        // Valid reply from the accused subject is admitted.
        prop_assert_eq!(log.append(&registry, &reply.encode()), Ok(reply_id));
        prop_assert_eq!(log.len(), 2);
        prop_assert_eq!(log.count_for_subject("server-y"), 2);
        prop_assert_eq!(log.replies_to(&claim_id).len(), 1);

        let summary = log.summary();
        prop_assert_eq!(summary.total_events, 2);
        prop_assert_eq!(summary.claims, 1);
        prop_assert_eq!(summary.replies, 1);
        prop_assert_eq!(summary.distinct_authors, 2);
        prop_assert_eq!(summary.distinct_subjects, 1);

        // Every evidence record leaves reputation score unaltered.
        for record in log.evidence() {
            prop_assert!(!record.alters_reputation_score());
            prop_assert_eq!(record.reputation_delta(), 0);
        }
    }

    #[test]
    fn claim_log_enforces_size_non_empty_and_binding_checks(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        extra_bytes in 1usize..64usize,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut registry = BindingRegistry::new();
        if registry.bind("server-a", key.verifying_key().to_bytes()).is_err() {
            return Err(TestCaseError::fail("failed to bind server-a"));
        }

        let mut log = ClaimLog::new();

        let empty_author = sign_event(
            &make_body(event_id, EventKind::Claim, String::new(), key.verifying_key().to_bytes(), String::from("server-b"), None, vec![1], 10, policy_digest, 20),
            &key,
        );
        prop_assert_eq!(log.append(&registry, &empty_author.encode()), Err(ClaimError::EmptyAuthor));

        let empty_subject = sign_event(
            &make_body(event_id, EventKind::Claim, String::from("server-a"), key.verifying_key().to_bytes(), String::new(), None, vec![1], 10, policy_digest, 20),
            &key,
        );
        prop_assert_eq!(log.append(&registry, &empty_subject.encode()), Err(ClaimError::EmptySubject));

        let empty_stmt = sign_event(
            &make_body(event_id, EventKind::Claim, String::from("server-a"), key.verifying_key().to_bytes(), String::from("server-b"), None, Vec::new(), 10, policy_digest, 20),
            &key,
        );
        prop_assert_eq!(log.append(&registry, &empty_stmt.encode()), Err(ClaimError::EmptyStatement));

        let oversized_len = MAX_STATEMENT_BYTES.saturating_add(extra_bytes);
        let oversized = sign_event(
            &make_body(event_id, EventKind::Claim, String::from("server-a"), key.verifying_key().to_bytes(), String::from("server-b"), None, vec![0x61; oversized_len], 10, policy_digest, 20),
            &key,
        );
        prop_assert_eq!(
            log.append(&registry, &oversized.encode()),
            Err(ClaimError::StatementTooLarge {
                len: oversized_len,
                max: MAX_STATEMENT_BYTES,
            })
        );

        // Unbound key fails with Binding error.
        let empty_registry = BindingRegistry::new();
        let valid_claim = sign_event(
            &make_body(event_id, EventKind::Claim, String::from("server-a"), key.verifying_key().to_bytes(), String::from("server-b"), None, vec![0x61; MAX_STATEMENT_BYTES], 10, policy_digest, 20),
            &key,
        );
        let binding_refused = matches!(
            log.append(&empty_registry, &valid_claim.encode()),
            Err(ClaimError::Binding(BindingError::UnknownIdentity(_) | BindingError::UnboundKey { .. }))
        );
        prop_assert!(binding_refused, "expected a binding refusal");

        // Exact MAX_STATEMENT_BYTES boundary succeeds under bound registry.
        prop_assert_eq!(log.append(&registry, &valid_claim.encode()), Ok(event_id));
    }
}
