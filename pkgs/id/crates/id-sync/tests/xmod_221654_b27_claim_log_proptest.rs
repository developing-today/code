//! Property-based tests for `id_sync::federation::slices::b27_claim_log`.
//!
//! Covers canonical `SignedEvent` encode/decode round-tripping, wire-framing
//! rejection on truncated or trailing-byte inputs, `ClaimLog::append`
//! identity-binding and reply-graph invariants, and zero-reputation-delta
//! evidence semantics.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::{
    ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent, sign_event,
};
use proptest::prelude::*;

fn non_empty_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,23}".prop_map(String::from)
}

fn valid_statement() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=128)
}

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
    #[test]
    fn signed_claim_round_trips_canonically(
        secret in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        author in non_empty_ident(),
        subject in non_empty_ident(),
        statement in valid_statement(),
        issued_at in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        expires_at in any::<u64>(),
    ) {
        let signing = SigningKey::from_bytes(&secret);
        let body = make_body(
            event_id,
            EventKind::Claim,
            author,
            signing.verifying_key().to_bytes(),
            subject,
            None,
            statement,
            issued_at,
            policy_digest,
            expires_at,
        );
        let signed = sign_event(&body, &signing);
        let wire = signed.encode();
        let decoded = SignedEvent::decode(&wire);
        prop_assert_eq!(decoded, Ok(signed));
    }

    #[test]
    fn signed_reply_round_trips_and_rejects_trailing_or_truncated_bytes(
        secret in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        target_id in any::<[u8; 32]>(),
        author in non_empty_ident(),
        subject in non_empty_ident(),
        statement in valid_statement(),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let signing = SigningKey::from_bytes(&secret);
        let body = make_body(
            event_id,
            EventKind::Reply,
            author,
            signing.verifying_key().to_bytes(),
            subject,
            Some(target_id),
            statement,
            100,
            [7u8; 32],
            200,
        );
        let signed = sign_event(&body, &signing);
        let wire = signed.encode();
        prop_assert_eq!(SignedEvent::decode(&wire), Ok(signed));

        let mut with_trailing = wire.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(SignedEvent::decode(&with_trailing), Err(ClaimError::Malformed));

        if !wire.is_empty() {
            let truncated = &wire[..wire.len() - 1];
            prop_assert!(SignedEvent::decode(truncated).is_err());
        }
    }

    #[test]
    fn claim_log_append_enforces_binding_duplicates_replies_and_evidence_invariants(
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        missing_id in any::<[u8; 32]>(),
        author_a in non_empty_ident(),
        author_b in non_empty_ident(),
        subject in non_empty_ident(),
        other_subject in non_empty_ident(),
        stmt_claim in valid_statement(),
        stmt_reply in valid_statement(),
    ) {
        prop_assume!(claim_id != reply_id);
        prop_assume!(missing_id != claim_id && missing_id != reply_id);
        prop_assume!(author_a != author_b);
        prop_assume!(subject != other_subject);

        let signing_a = SigningKey::from_bytes(&secret_a);
        let signing_b = SigningKey::from_bytes(&secret_b);
        let vk_a = signing_a.verifying_key().to_bytes();
        let vk_b = signing_b.verifying_key().to_bytes();
        prop_assume!(vk_a != vk_b);

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind(&author_a, vk_a).is_ok());
        prop_assert!(registry.bind(&author_b, vk_b).is_ok());

        let mut log = ClaimLog::new();
        let claim = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                author_a.clone(),
                vk_a,
                subject.clone(),
                None,
                stmt_claim,
                10,
                [1u8; 32],
                100,
            ),
            &signing_a,
        );
        let claim_wire = claim.encode();
        prop_assert_eq!(log.append(&registry, &claim_wire), Ok(claim_id));
        prop_assert_eq!(
            log.append(&registry, &claim_wire),
            Err(ClaimError::DuplicateId(claim_id))
        );

        let orphan_reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                author_b.clone(),
                vk_b,
                subject.clone(),
                Some(missing_id),
                stmt_reply.clone(),
                11,
                [1u8; 32],
                100,
            ),
            &signing_b,
        );
        prop_assert_eq!(
            log.append(&registry, &orphan_reply.encode()),
            Err(ClaimError::UnknownTarget(missing_id))
        );

        let wrong_subject_reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                author_b.clone(),
                vk_b,
                other_subject.clone(),
                Some(claim_id),
                stmt_reply.clone(),
                12,
                [1u8; 32],
                100,
            ),
            &signing_b,
        );
        prop_assert_eq!(
            log.append(&registry, &wrong_subject_reply.encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: subject.clone(),
                reply_subject: other_subject,
            })
        );

        let valid_reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                author_b,
                vk_b,
                subject.clone(),
                Some(claim_id),
                stmt_reply,
                13,
                [1u8; 32],
                100,
            ),
            &signing_b,
        );
        prop_assert_eq!(log.append(&registry, &valid_reply.encode()), Ok(reply_id));

        let summary = log.summary();
        prop_assert_eq!(summary.total_events, 2);
        prop_assert_eq!(summary.claims, 1);
        prop_assert_eq!(summary.replies, 1);
        prop_assert_eq!(summary.distinct_authors, 2);
        prop_assert_eq!(summary.distinct_subjects, 1);
        prop_assert_eq!(log.count_for_subject(&subject), 2);
        prop_assert_eq!(log.replies_to(&claim_id).len(), 1);

        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    #[test]
    fn oversized_statement_is_rejected_before_admission(
        secret in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        extra in 1usize..=64,
    ) {
        let signing = SigningKey::from_bytes(&secret);
        let vk = signing.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("alice", vk).is_ok());

        let len = MAX_STATEMENT_BYTES + extra;
        let oversized = sign_event(
            &make_body(
                event_id,
                EventKind::Claim,
                "alice".to_owned(),
                vk,
                "bob".to_owned(),
                None,
                vec![b'x'; len],
                10,
                [0u8; 32],
                100,
            ),
            &signing,
        );
        let mut log = ClaimLog::new();
        prop_assert_eq!(
            log.append(&registry, &oversized.encode()),
            Err(ClaimError::StatementTooLarge {
                len,
                max: MAX_STATEMENT_BYTES,
            })
        );
        prop_assert!(log.is_empty());
    }
}
