#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::federation::slices::b27_claim_log`] (Run 123).
//!
//! Covers `EventBody::canonical_bytes` domain separation, `SignedEvent` wire
//! encode/decode round-trips and malformed/unknown-kind rejection, and
//! `ClaimLog::append` validation (empty fields, statement length ceiling,
//! reply target existence and subject matching, B05 signer binding, duplicate
//! id rejection, and reputation-neutral `Evidence` reporting).
//!
//! Refs #10231, #9110.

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
    #[test]
    fn signed_event_wire_roundtrip_domain_prefix_and_corruption_rejection(
        event_id in any::<[u8; 32]>(),
        is_reply in any::<bool>(),
        reply_target in any::<[u8; 32]>(),
        author_id in "[a-z0-9]{1,12}",
        subject_id in "[a-z0-9]{1,12}",
        statement in prop::collection::vec(any::<u8>(), 1..=64),
        issued_at in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        expires_at in any::<u64>(),
        signing_seed in any::<[u8; 32]>(),
        bad_tag in prop_oneof![Just(0u8), 3u8..=255u8],
    ) {
        let key = SigningKey::from_bytes(&signing_seed);
        let pk = key.verifying_key().to_bytes();
        let (kind, in_reply_to) = if is_reply {
            (EventKind::Reply, Some(reply_target))
        } else {
            (EventKind::Claim, None)
        };

        prop_assert_eq!(EventKind::ALL.len(), 2);
        prop_assert_eq!(EventKind::Claim.as_str(), "claim");
        prop_assert_eq!(EventKind::Reply.as_str(), "reply");

        let body = make_body(
            event_id,
            kind,
            author_id,
            pk,
            subject_id,
            in_reply_to,
            statement,
            issued_at,
            policy_digest,
            expires_at,
        );
        prop_assert!(body.canonical_bytes().starts_with(CLAIM_DOMAIN));

        let signed = sign_event(&body, &key);
        let wire = signed.encode();
        let decoded = SignedEvent::decode(&wire).unwrap();
        prop_assert_eq!(decoded, signed);

        // Truncated wire bytes are rejected as Malformed.
        let truncated = &wire[..wire.len() - 1];
        prop_assert_eq!(SignedEvent::decode(truncated), Err(ClaimError::Malformed));

        // Trailing garbage byte is rejected as Malformed.
        let mut extended = wire.clone();
        extended.push(0xAA);
        prop_assert_eq!(SignedEvent::decode(&extended), Err(ClaimError::Malformed));

        // Invalid kind tag at offset CLAIM_DOMAIN.len() + 32 is rejected as UnknownKind.
        let mut bad_kind_wire = wire;
        let tag_offset = CLAIM_DOMAIN.len() + 32;
        bad_kind_wire[tag_offset] = bad_tag;
        prop_assert_eq!(
            SignedEvent::decode(&bad_kind_wire),
            Err(ClaimError::UnknownKind(bad_tag))
        );
    }

    #[test]
    fn claim_log_append_enforces_binding_replies_limits_and_evidence_neutrality(
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        missing_target in any::<[u8; 32]>(),
        claimant_seed in any::<[u8; 32]>(),
        responder_seed in any::<[u8; 32]>(),
        unbound_seed in any::<[u8; 32]>(),
        subject in "[a-z]{2,10}",
        other_subject in "[a-z]{2,10}",
        claim_stmt in prop::collection::vec(any::<u8>(), 1..=64),
        reply_stmt in prop::collection::vec(any::<u8>(), 1..=64),
        policy_digest in any::<[u8; 32]>(),
        issued_at in 1u64..100_000,
    ) {
        prop_assume!(claim_id != reply_id);
        prop_assume!(missing_target != claim_id && missing_target != reply_id);
        prop_assume!(subject != other_subject);

        let claimant_key = SigningKey::from_bytes(&claimant_seed);
        let responder_key = SigningKey::from_bytes(&responder_seed);
        let unbound_key = SigningKey::from_bytes(&unbound_seed);
        let claimant_pk = claimant_key.verifying_key().to_bytes();
        let responder_pk = responder_key.verifying_key().to_bytes();
        let unbound_pk = unbound_key.verifying_key().to_bytes();
        prop_assume!(claimant_pk != responder_pk && claimant_pk != unbound_pk && responder_pk != unbound_pk);

        let mut registry = BindingRegistry::new();
        registry.bind("alice", claimant_pk).unwrap();
        registry.bind("bob", responder_pk).unwrap();

        let mut log = ClaimLog::new();
        prop_assert!(log.is_empty());
        prop_assert_eq!(log.len(), 0);

        let expires_at = issued_at.saturating_add(3600);
        let claim_body = make_body(
            claim_id,
            EventKind::Claim,
            "alice".to_owned(),
            claimant_pk,
            subject.clone(),
            None,
            claim_stmt.clone(),
            issued_at,
            policy_digest,
            expires_at,
        );
        let claim_wire = sign_event(&claim_body, &claimant_key).encode();

        // Admit valid claim.
        prop_assert_eq!(log.append(&registry, &claim_wire), Ok(claim_id));
        prop_assert_eq!(log.len(), 1);
        prop_assert!(!log.is_empty());
        prop_assert!(log.contains(&claim_id));
        prop_assert_eq!(log.count_for_subject(&subject), 1);
        prop_assert!(log.get(&claim_id).is_some());

        // Re-appending the same event id is rejected as DuplicateId.
        prop_assert_eq!(
            log.append(&registry, &claim_wire),
            Err(ClaimError::DuplicateId(claim_id))
        );

        // Reply to unknown target -> UnknownTarget.
        let orphan_reply = make_body(
            reply_id,
            EventKind::Reply,
            "bob".to_owned(),
            responder_pk,
            subject.clone(),
            Some(missing_target),
            reply_stmt.clone(),
            issued_at + 1,
            policy_digest,
            expires_at,
        );
        prop_assert_eq!(
            log.append(&registry, &sign_event(&orphan_reply, &responder_key).encode()),
            Err(ClaimError::UnknownTarget(missing_target))
        );

        // Reply with mismatched subject -> SubjectMismatch.
        let bad_subject_reply = make_body(
            reply_id,
            EventKind::Reply,
            "bob".to_owned(),
            responder_pk,
            other_subject.clone(),
            Some(claim_id),
            reply_stmt.clone(),
            issued_at + 1,
            policy_digest,
            expires_at,
        );
        prop_assert_eq!(
            log.append(&registry, &sign_event(&bad_subject_reply, &responder_key).encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: subject.clone(),
                reply_subject: other_subject,
            })
        );

        // Valid reply referencing claim_id with matching subject succeeds.
        let valid_reply = make_body(
            reply_id,
            EventKind::Reply,
            "bob".to_owned(),
            responder_pk,
            subject.clone(),
            Some(claim_id),
            reply_stmt,
            issued_at + 2,
            policy_digest,
            expires_at,
        );
        prop_assert_eq!(
            log.append(&registry, &sign_event(&valid_reply, &responder_key).encode()),
            Ok(reply_id)
        );
        prop_assert_eq!(log.len(), 2);
        prop_assert_eq!(log.count_for_subject(&subject), 2);
        prop_assert_eq!(log.replies_to(&claim_id).len(), 1);
        prop_assert_eq!(log.iter().count(), 2);

        // Evidence records are strictly reputation-neutral.
        let evidence: Vec<_> = log.evidence().collect();
        prop_assert_eq!(evidence.len(), 2);
        for ev in &evidence {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }

        // Empty author, subject, statement, and oversized statement are rejected.
        let mut empty_author = claim_body.clone();
        empty_author.event_id = missing_target;
        empty_author.author = String::new();
        prop_assert_eq!(
            log.append(&registry, &sign_event(&empty_author, &claimant_key).encode()),
            Err(ClaimError::EmptyAuthor)
        );

        let mut empty_subject = claim_body.clone();
        empty_subject.event_id = missing_target;
        empty_subject.subject = String::new();
        prop_assert_eq!(
            log.append(&registry, &sign_event(&empty_subject, &claimant_key).encode()),
            Err(ClaimError::EmptySubject)
        );

        let mut empty_stmt = claim_body.clone();
        empty_stmt.event_id = missing_target;
        empty_stmt.statement = Vec::new();
        prop_assert_eq!(
            log.append(&registry, &sign_event(&empty_stmt, &claimant_key).encode()),
            Err(ClaimError::EmptyStatement)
        );

        let mut big_stmt = claim_body.clone();
        big_stmt.event_id = missing_target;
        big_stmt.statement = vec![0x42; MAX_STATEMENT_BYTES + 1];
        prop_assert_eq!(
            log.append(&registry, &sign_event(&big_stmt, &claimant_key).encode()),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + 1,
                max: MAX_STATEMENT_BYTES,
            })
        );

        // Unbound signing key fails closed with BindingError::UnboundKey.
        let mut unbound_claim = claim_body;
        unbound_claim.event_id = missing_target;
        unbound_claim.author_key = unbound_pk;
        let unbound_err = log
            .append(&registry, &sign_event(&unbound_claim, &unbound_key).encode())
            .unwrap_err();
        prop_assert!(matches!(
            unbound_err,
            ClaimError::Binding(BindingError::UnboundKey { .. })
        ), "expected UnboundKey binding error");
    }
}
