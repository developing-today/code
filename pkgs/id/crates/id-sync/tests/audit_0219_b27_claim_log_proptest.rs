//! Property-based audit suite for `id_sync::federation::slices::b27_claim_log`
//! (Refs #4406, #25105).
//!
//! Covers `SignedEvent` canonical encode/decode round-trips and fail-closed
//! rejection, equal `MAX_STATEMENT_BYTES` bounds for claims and replies,
//! B05 signer-binding enforcement, reply-chain and subject-matching invariants,
//! duplicate-id rejection, `ClaimLogSummary` telemetry, and S1.98
//! reputation-neutral `Evidence` guarantees.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent,
    sign_event,
};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z0-9._-]{1,20}"
}

fn arb_statement() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=96)
}

fn make_body(
    event_id: [u8; 32],
    kind: EventKind,
    author: &str,
    key: &SigningKey,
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
        author_key: key.verifying_key().to_bytes(),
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
    fn signed_event_wire_roundtrip_and_fail_closed_decoding(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        is_reply in any::<bool>(),
        reply_target in any::<[u8; 32]>(),
        author in arb_ident(),
        subject in arb_ident(),
        statement in arb_statement(),
        issued_at in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        expires_at in any::<u64>(),
        extra in prop::collection::vec(any::<u8>(), 1..6),
        bad_kind in prop_oneof![Just(0_u8), 3_u8..=u8::MAX],
    ) {
        prop_assert_eq!(EventKind::ALL, [EventKind::Claim, EventKind::Reply]);
        prop_assert_eq!(EventKind::Claim.as_str(), "claim");
        prop_assert_eq!(EventKind::Reply.as_str(), "reply");

        let key = SigningKey::from_bytes(&seed);
        let body = make_body(
            event_id,
            if is_reply { EventKind::Reply } else { EventKind::Claim },
            &author,
            &key,
            &subject,
            if is_reply { Some(reply_target) } else { None },
            statement,
            issued_at,
            policy_digest,
            expires_at,
        );
        let signed = sign_event(&body, &key);
        let wire = signed.encode();
        prop_assert!(wire.starts_with(CLAIM_DOMAIN));

        let decoded = SignedEvent::decode(&wire).expect("canonical signed event decodes");
        prop_assert_eq!(decoded, signed);

        // Trailing bytes rejected.
        let mut with_trailing = wire.clone();
        with_trailing.extend_from_slice(&extra);
        prop_assert_eq!(SignedEvent::decode(&with_trailing), Err(ClaimError::Malformed));

        // Truncated wire rejected.
        prop_assert_eq!(SignedEvent::decode(&wire[..wire.len() - 1]), Err(ClaimError::Malformed));

        // Wrong domain prefix rejected.
        let mut bad_domain = wire.clone();
        bad_domain[0] ^= 0xFF;
        prop_assert_eq!(SignedEvent::decode(&bad_domain), Err(ClaimError::Malformed));

        // Unknown kind tag rejected with ClaimError::UnknownKind.
        let mut bad_tag_wire = wire;
        let tag_offset = CLAIM_DOMAIN.len() + 32;
        bad_tag_wire[tag_offset] = bad_kind;
        prop_assert_eq!(
            SignedEvent::decode(&bad_tag_wire),
            Err(ClaimError::UnknownKind(bad_kind))
        );
    }

    #[test]
    fn claim_log_validation_boundaries_and_binding_enforcement(
        seed_bound in any::<[u8; 32]>(),
        seed_unbound in any::<[u8; 32]>(),
        author in arb_ident(),
        subject in arb_ident(),
        id_seed in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        issued_at in any::<u64>(),
        expires_at in any::<u64>(),
    ) {
        prop_assume!(seed_bound != seed_unbound);

        let bound_key = SigningKey::from_bytes(&seed_bound);
        let unbound_key = SigningKey::from_bytes(&seed_unbound);
        let mut registry = BindingRegistry::new();
        registry
            .bind(&author, bound_key.verifying_key().to_bytes())
            .expect("bind author");

        let mut log = ClaimLog::new();
        prop_assert!(log.is_empty());
        prop_assert_eq!(log.len(), 0);

        let id_at = |n: u8| {
            let mut out = id_seed;
            out[0] = out[0].wrapping_add(n);
            out
        };

        // Empty author rejected.
        let empty_author = sign_event(
            &make_body(id_at(1), EventKind::Claim, "", &bound_key, &subject, None, b"x".to_vec(), issued_at, policy_digest, expires_at),
            &bound_key,
        );
        prop_assert_eq!(log.append(&registry, &empty_author.encode()), Err(ClaimError::EmptyAuthor));

        // Empty subject rejected.
        let empty_subject = sign_event(
            &make_body(id_at(2), EventKind::Claim, &author, &bound_key, "", None, b"x".to_vec(), issued_at, policy_digest, expires_at),
            &bound_key,
        );
        prop_assert_eq!(log.append(&registry, &empty_subject.encode()), Err(ClaimError::EmptySubject));

        // Empty statement rejected.
        let empty_stmt = sign_event(
            &make_body(id_at(3), EventKind::Claim, &author, &bound_key, &subject, None, Vec::new(), issued_at, policy_digest, expires_at),
            &bound_key,
        );
        prop_assert_eq!(log.append(&registry, &empty_stmt.encode()), Err(ClaimError::EmptyStatement));

        // Oversized statement (> MAX_STATEMENT_BYTES) rejected for claim.
        let oversized = sign_event(
            &make_body(
                id_at(4),
                EventKind::Claim,
                &author,
                &bound_key,
                &subject,
                None,
                vec![b'a'; MAX_STATEMENT_BYTES + 1],
                issued_at,
                policy_digest,
                expires_at,
            ),
            &bound_key,
        );
        prop_assert_eq!(
            log.append(&registry, &oversized.encode()),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + 1,
                max: MAX_STATEMENT_BYTES,
            })
        );

        // Unbound key rejected with ClaimError::Binding(_).
        let unbound_evt = sign_event(
            &make_body(id_at(5), EventKind::Claim, &author, &unbound_key, &subject, None, b"ok".to_vec(), issued_at, policy_digest, expires_at),
            &unbound_key,
        );
        prop_assert!(matches!(
            log.append(&registry, &unbound_evt.encode()),
            Err(ClaimError::Binding(_))
        ));

        // Tampered signature rejected with ClaimError::Binding(_).
        let mut tampered = sign_event(
            &make_body(id_at(6), EventKind::Claim, &author, &bound_key, &subject, None, b"ok".to_vec(), issued_at, policy_digest, expires_at),
            &bound_key,
        );
        tampered.signature[0] ^= 0x01;
        prop_assert!(matches!(
            log.append(&registry, &tampered.encode()),
            Err(ClaimError::Binding(_))
        ));

        // Exact MAX_STATEMENT_BYTES boundary admitted for claim and reply equally.
        let claim_id = id_at(7);
        let max_claim = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                &author,
                &bound_key,
                &subject,
                None,
                vec![b'c'; MAX_STATEMENT_BYTES],
                issued_at,
                policy_digest,
                expires_at,
            ),
            &bound_key,
        );
        prop_assert_eq!(log.append(&registry, &max_claim.encode()), Ok(claim_id));

        let reply_id = id_at(8);
        let max_reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                &author,
                &bound_key,
                &subject,
                Some(claim_id),
                vec![b'r'; MAX_STATEMENT_BYTES],
                issued_at,
                policy_digest,
                expires_at,
            ),
            &bound_key,
        );
        prop_assert_eq!(log.append(&registry, &max_reply.encode()), Ok(reply_id));
        prop_assert_eq!(log.len(), 2);
    }

    #[test]
    fn claim_log_reply_chains_duplicates_evidence_and_summary(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        id_seed in any::<[u8; 32]>(),
        stmt_claim in arb_statement(),
        stmt_reply in arb_statement(),
        stmt_correction in arb_statement(),
        policy_digest in any::<[u8; 32]>(),
    ) {
        prop_assume!(seed_a != seed_b);

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let mut registry = BindingRegistry::new();
        registry.bind("server-a", key_a.verifying_key().to_bytes()).expect("bind a");
        registry.bind("server-b", key_b.verifying_key().to_bytes()).expect("bind b");

        let mut log = ClaimLog::new();
        let id_at = |n: u8| {
            let mut out = id_seed;
            out[0] = out[0].wrapping_add(n);
            out
        };

        let claim_id = id_at(1);
        let reply_id = id_at(2);
        let correction_id = id_at(3);
        let missing_id = id_at(99);

        // Reply to unknown target fails.
        let orphan_reply = sign_event(
            &make_body(reply_id, EventKind::Reply, "server-b", &key_b, "server-b", Some(missing_id), stmt_reply.clone(), 10, policy_digest, 100),
            &key_b,
        );
        prop_assert_eq!(
            log.append(&registry, &orphan_reply.encode()),
            Err(ClaimError::UnknownTarget(missing_id))
        );

        // Append initial claim about server-b by server-a.
        let claim = sign_event(
            &make_body(claim_id, EventKind::Claim, "server-a", &key_a, "server-b", None, stmt_claim, 10, policy_digest, 100),
            &key_a,
        );
        prop_assert_eq!(log.append(&registry, &claim.encode()), Ok(claim_id));
        prop_assert!(log.contains(&claim_id));

        // Duplicate id rejected.
        prop_assert_eq!(
            log.append(&registry, &claim.encode()),
            Err(ClaimError::DuplicateId(claim_id))
        );

        // Reply with wrong subject rejected.
        let bad_subj_reply = sign_event(
            &make_body(reply_id, EventKind::Reply, "server-b", &key_b, "server-c", Some(claim_id), stmt_reply.clone(), 11, policy_digest, 100),
            &key_b,
        );
        prop_assert_eq!(
            log.append(&registry, &bad_subj_reply.encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: "server-b".to_owned(),
                reply_subject: "server-c".to_owned(),
            })
        );

        // Valid reply from accused server-b.
        let reply = sign_event(
            &make_body(reply_id, EventKind::Reply, "server-b", &key_b, "server-b", Some(claim_id), stmt_reply, 12, policy_digest, 100),
            &key_b,
        );
        prop_assert_eq!(log.append(&registry, &reply.encode()), Ok(reply_id));

        // Correction reply targeting the reply itself with matching subject succeeds.
        let correction = sign_event(
            &make_body(correction_id, EventKind::Reply, "server-a", &key_a, "server-b", Some(reply_id), stmt_correction, 13, policy_digest, 100),
            &key_a,
        );
        prop_assert_eq!(log.append(&registry, &correction.encode()), Ok(correction_id));

        // Admission order and replies_to.
        let ids: Vec<[u8; 32]> = log.iter().map(|e| e.body.event_id).collect();
        prop_assert_eq!(ids, vec![claim_id, reply_id, correction_id]);
        prop_assert_eq!(log.replies_to(&claim_id).len(), 1);
        prop_assert_eq!(log.replies_to(&reply_id).len(), 1);
        prop_assert_eq!(log.replies_to(&correction_id).len(), 0);
        prop_assert_eq!(log.count_for_subject("server-b"), 3);
        prop_assert_eq!(log.count_for_subject("server-a"), 0);

        // Evidence is strictly reputation-neutral (S1.98).
        let evidence: Vec<_> = log.evidence().collect();
        prop_assert_eq!(evidence.len(), 3);
        for item in &evidence {
            prop_assert!(!item.alters_reputation_score());
            prop_assert_eq!(item.reputation_delta(), 0);
        }

        // Summary accounting matches exact sets.
        let summary = log.summary();
        let authors: BTreeSet<&str> = log.iter().map(|e| e.body.author.as_str()).collect();
        let subjects: BTreeSet<&str> = log.iter().map(|e| e.body.subject.as_str()).collect();
        prop_assert_eq!(summary.total_events, 3);
        prop_assert_eq!(summary.claims, 1);
        prop_assert_eq!(summary.replies, 2);
        prop_assert_eq!(summary.distinct_authors, authors.len());
        prop_assert_eq!(summary.distinct_subjects, subjects.len());
    }
}
