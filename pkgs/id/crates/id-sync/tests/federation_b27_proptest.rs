//! Property-based tests for `id_sync::federation::slices::b27_claim_log`.
//!
//! Verifies `SignedEvent` canonical wire encode/decode round-trips, trailing
//! and unknown-tag rejection, `ClaimLog::append` signer-binding enforcement,
//! reply target and same-subject validation, `MAX_STATEMENT_BYTES` bounds,
//! duplicate-ID rejection, and zero-reputation-delta evidence invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent,
    sign_event,
};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9][a-zA-Z0-9._-]{0,23}"
}

proptest! {
    #[test]
    fn signed_event_wire_round_trip_and_malformed_rejection(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        is_reply in any::<bool>(),
        reply_target in any::<[u8; 32]>(),
        author in arb_ident(),
        subject in arb_ident(),
        statement in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        expires_at in any::<u64>(),
        trailing in prop::collection::vec(any::<u8>(), 1..8),
        bad_tag in (3u8..=255u8),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let (kind, in_reply_to) = if is_reply {
            (EventKind::Reply, Some(reply_target))
        } else {
            (EventKind::Claim, None)
        };
        let body = EventBody {
            event_id,
            kind,
            author,
            author_key: vk,
            subject,
            in_reply_to,
            statement,
            issued_at,
            policy_digest,
            expires_at,
        };
        let signed = sign_event(&body, &sk);
        let wire = signed.encode();

        let decoded = SignedEvent::decode(&wire).unwrap();
        prop_assert_eq!(decoded, signed);

        // Trailing bytes fail closed with Malformed.
        let mut with_trailing = wire.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(SignedEvent::decode(&with_trailing), Err(ClaimError::Malformed));

        // Unknown kind tag fails closed with UnknownKind(bad_tag).
        let mut with_bad_tag = wire;
        let tag_offset = CLAIM_DOMAIN.len() + 32;
        with_bad_tag[tag_offset] = bad_tag;
        prop_assert_eq!(
            SignedEvent::decode(&with_bad_tag),
            Err(ClaimError::UnknownKind(bad_tag))
        );
    }

    #[test]
    fn claim_log_append_reply_subject_matching_and_evidence_invariants(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        bad_reply_id in any::<[u8; 32]>(),
        author_a in arb_ident(),
        author_b in arb_ident(),
        subject in arb_ident(),
        other_subject in arb_ident(),
        stmt_claim in prop::collection::vec(any::<u8>(), 1..64),
        stmt_reply in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in any::<u64>(),
        expires_at in any::<u64>(),
    ) {
        prop_assume!(claim_id != reply_id && reply_id != bad_reply_id && claim_id != bad_reply_id);
        prop_assume!(subject != other_subject);

        let sk_a = SigningKey::from_bytes(&seed_a);
        let vk_a = sk_a.verifying_key().to_bytes();
        let sk_b = SigningKey::from_bytes(&seed_b);
        let vk_b = sk_b.verifying_key().to_bytes();
        prop_assume!(vk_a != vk_b);

        let mut registry = BindingRegistry::new();
        registry.bind(&author_a, vk_a).unwrap();
        registry.bind(&author_b, vk_b).unwrap();

        let mut log = ClaimLog::new();
        prop_assert!(log.is_empty());

        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: author_a.clone(),
            author_key: vk_a,
            subject: subject.clone(),
            in_reply_to: None,
            statement: stmt_claim,
            issued_at,
            policy_digest: [0x11; 32],
            expires_at,
        };
        let claim_wire = sign_event(&claim_body, &sk_a).encode();

        // Reply before target claim exists fails closed with UnknownTarget.
        let reply_body = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: author_b.clone(),
            author_key: vk_b,
            subject: subject.clone(),
            in_reply_to: Some(claim_id),
            statement: stmt_reply.clone(),
            issued_at: issued_at.saturating_add(1),
            policy_digest: [0x11; 32],
            expires_at,
        };
        let reply_wire = sign_event(&reply_body, &sk_b).encode();
        prop_assert_eq!(
            log.append(&registry, &reply_wire),
            Err(ClaimError::UnknownTarget(claim_id))
        );

        // Append claim succeeds; duplicate claim fails closed with DuplicateId.
        prop_assert_eq!(log.append(&registry, &claim_wire), Ok(claim_id));
        prop_assert_eq!(
            log.append(&registry, &claim_wire),
            Err(ClaimError::DuplicateId(claim_id))
        );

        // Reply naming a different subject fails closed with SubjectMismatch.
        let bad_subj_body = EventBody {
            event_id: bad_reply_id,
            kind: EventKind::Reply,
            author: author_b,
            author_key: vk_b,
            subject: other_subject.clone(),
            in_reply_to: Some(claim_id),
            statement: stmt_reply,
            issued_at: issued_at.saturating_add(2),
            policy_digest: [0x11; 32],
            expires_at,
        };
        let bad_subj_wire = sign_event(&bad_subj_body, &sk_b).encode();
        prop_assert_eq!(
            log.append(&registry, &bad_subj_wire),
            Err(ClaimError::SubjectMismatch {
                target_subject: subject,
                reply_subject: other_subject,
            })
        );

        // Matching reply appends cleanly.
        prop_assert_eq!(log.append(&registry, &reply_wire), Ok(reply_id));
        prop_assert_eq!(log.len(), 2);
        prop_assert!(log.get(&claim_id).is_some());
        prop_assert!(log.get(&reply_id).is_some());

        // Every Evidence entry never alters reputation score and has delta 0.
        let evs: Vec<_> = log.evidence().collect();
        prop_assert_eq!(evs.len(), 2);
        for ev in evs {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    #[test]
    fn claim_log_rejects_oversized_empty_and_unbound_events(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        extra_len in 1usize..64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        registry.bind("alice", vk).unwrap();
        let mut log = ClaimLog::new();

        // Statement exceeding MAX_STATEMENT_BYTES fails closed.
        let oversized = EventBody {
            event_id,
            kind: EventKind::Claim,
            author: "alice".to_owned(),
            author_key: vk,
            subject: "bob".to_owned(),
            in_reply_to: None,
            statement: vec![b'x'; MAX_STATEMENT_BYTES + extra_len],
            issued_at: 1,
            policy_digest: [0; 32],
            expires_at: 10,
        };
        prop_assert_eq!(
            log.append(&registry, &sign_event(&oversized, &sk).encode()),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + extra_len,
                max: MAX_STATEMENT_BYTES,
            })
        );

        // Empty statement fails closed.
        let mut empty_stmt = oversized.clone();
        empty_stmt.statement = Vec::new();
        prop_assert_eq!(
            log.append(&registry, &sign_event(&empty_stmt, &sk).encode()),
            Err(ClaimError::EmptyStatement)
        );

        // Unbound author fails closed with ClaimError::Binding(_).
        let mut unbound = oversized;
        unbound.statement = b"ok".to_vec();
        unbound.author = "unregistered".to_owned();
        prop_assert!(matches!(
            log.append(&registry, &sign_event(&unbound, &sk).encode()),
            Err(ClaimError::Binding(_))
        ));
    }
}
