//! Property-based audit suite for `id_sync::federation::slices::b27_claim_log` (Run 71, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::{BindingError, BindingRegistry};
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent,
    sign_event,
};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,20}"
}

fn statement_strategy() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=64)
}

proptest! {
    /// Any valid `Claim` or `Reply` `SignedEvent` round-trips losslessly through `encode`/`decode`,
    /// while truncated payloads, trailing bytes, bad domain prefixes, and unknown kind tags fail.
    #[test]
    fn signed_event_wire_roundtrip_and_tamper_rejection(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        target_id in any::<[u8; 32]>(),
        is_reply in any::<bool>(),
        author in ident_strategy(),
        subject in ident_strategy(),
        statement in statement_strategy(),
        issued_at in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        expires_at in any::<u64>(),
        extra_byte in any::<u8>(),
        bad_tag in 3_u8..=u8::MAX,
    ) {
        let signing = SigningKey::from_bytes(&seed);
        let body = EventBody {
            event_id,
            kind: if is_reply { EventKind::Reply } else { EventKind::Claim },
            author,
            author_key: signing.verifying_key().to_bytes(),
            subject,
            in_reply_to: is_reply.then_some(target_id),
            statement,
            issued_at,
            policy_digest,
            expires_at,
        };
        let signed = sign_event(&body, &signing);
        let wire = signed.encode();

        let decoded = SignedEvent::decode(&wire);
        prop_assert_eq!(decoded, Ok(signed));

        // Trailing bytes are rejected as Malformed.
        let mut with_trailing = wire.clone();
        with_trailing.push(extra_byte);
        prop_assert_eq!(SignedEvent::decode(&with_trailing), Err(ClaimError::Malformed));

        // Any strict prefix (truncation) is rejected.
        let truncated = &wire[..wire.len() - 1];
        prop_assert_eq!(SignedEvent::decode(truncated), Err(ClaimError::Malformed));

        // Corrupting the domain prefix is rejected as Malformed.
        let mut bad_domain = wire.clone();
        bad_domain[0] ^= 0xff;
        prop_assert_eq!(SignedEvent::decode(&bad_domain), Err(ClaimError::Malformed));

        // Unknown kind tag byte (immediately after CLAIM_DOMAIN + 32-byte event_id).
        let tag_idx = CLAIM_DOMAIN.len() + 32;
        let mut bad_kind = wire;
        bad_kind[tag_idx] = bad_tag;
        prop_assert_eq!(SignedEvent::decode(&bad_kind), Err(ClaimError::UnknownKind(bad_tag)));
    }

    /// Admitting a bound claim and a bound same-subject reply updates `ClaimLog` queries,
    /// `summary()`, and `evidence()` consistently, enforces append-only duplicate rejection,
    /// and guarantees every `Evidence` record never alters reputation scores directly.
    #[test]
    fn claim_and_reply_admission_evidence_and_summary_invariants(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        author_a in ident_strategy(),
        author_b in ident_strategy(),
        subject in ident_strategy(),
        claim_stmt in statement_strategy(),
        reply_stmt in statement_strategy(),
        issued_at in any::<u64>(),
        expires_at in any::<u64>(),
    ) {
        prop_assume!(claim_id != reply_id);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        prop_assume!(key_a.verifying_key().to_bytes() != key_b.verifying_key().to_bytes());

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind(&author_a, key_a.verifying_key().to_bytes()).is_ok());
        prop_assert!(registry.bind(&author_b, key_b.verifying_key().to_bytes()).is_ok());

        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: author_a.clone(),
            author_key: key_a.verifying_key().to_bytes(),
            subject: subject.clone(),
            in_reply_to: None,
            statement: claim_stmt,
            issued_at,
            policy_digest: [0x11; 32],
            expires_at,
        };
        let claim_wire = sign_event(&claim_body, &key_a).encode();

        let reply_body = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: author_b.clone(),
            author_key: key_b.verifying_key().to_bytes(),
            subject: subject.clone(),
            in_reply_to: Some(claim_id),
            statement: reply_stmt,
            issued_at: issued_at.saturating_add(1),
            policy_digest: [0x22; 32],
            expires_at,
        };
        let reply_wire = sign_event(&reply_body, &key_b).encode();

        let mut log = ClaimLog::new();
        prop_assert!(log.is_empty());

        // Reply before its target claim is refused with UnknownTarget.
        prop_assert_eq!(
            log.append(&registry, &reply_wire),
            Err(ClaimError::UnknownTarget(claim_id))
        );
        prop_assert_eq!(log.len(), 0);

        // Append claim, then reply.
        prop_assert_eq!(log.append(&registry, &claim_wire), Ok(claim_id));
        prop_assert_eq!(log.append(&registry, &reply_wire), Ok(reply_id));
        prop_assert_eq!(log.len(), 2);
        prop_assert!(log.contains(&claim_id));
        prop_assert!(log.contains(&reply_id));
        prop_assert!(log.get(&claim_id).is_some());
        prop_assert_eq!(log.count_for_subject(&subject), 2);
        prop_assert_eq!(log.replies_to(&claim_id).len(), 1);
        prop_assert_eq!(log.replies_to(&claim_id)[0].body.event_id, reply_id);

        // Re-appending an already-logged event id is rejected with DuplicateId.
        prop_assert_eq!(
            log.append(&registry, &claim_wire),
            Err(ClaimError::DuplicateId(claim_id))
        );
        prop_assert_eq!(log.len(), 2);

        // Summary counts match log contents.
        let summary = log.summary();
        prop_assert_eq!(summary.total_events, 2);
        prop_assert_eq!(summary.claims, 1);
        prop_assert_eq!(summary.replies, 1);
        prop_assert_eq!(
            summary.distinct_authors,
            if author_a == author_b { 1 } else { 2 }
        );
        prop_assert_eq!(summary.distinct_subjects, 1);

        // Every Evidence record is non-verdict: alters_reputation_score == false, delta == 0.
        let evidence: Vec<_> = log.evidence().collect();
        prop_assert_eq!(evidence.len(), 2);
        for ev in &evidence {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    /// Empty fields, oversized statements, subject mismatches, unbound keys, and bad signatures
    /// are all rejected with their exact `ClaimError` variants while leaving the log unchanged.
    #[test]
    fn validation_and_binding_error_paths_leave_log_unchanged(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        author in ident_strategy(),
        subject in ident_strategy(),
        other_subject in ident_strategy(),
        extra_len in 1_usize..=128_usize,
    ) {
        prop_assume!(claim_id != reply_id);
        prop_assume!(subject != other_subject);
        let key = SigningKey::from_bytes(&seed);
        let unbound_key = SigningKey::from_bytes(&other_seed);
        prop_assume!(key.verifying_key().to_bytes() != unbound_key.verifying_key().to_bytes());

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind(&author, key.verifying_key().to_bytes()).is_ok());

        let make_claim = |a: &str, s: &str, stmt: Vec<u8>, k: &SigningKey| -> Vec<u8> {
            let body = EventBody {
                event_id: claim_id,
                kind: EventKind::Claim,
                author: a.to_owned(),
                author_key: k.verifying_key().to_bytes(),
                subject: s.to_owned(),
                in_reply_to: None,
                statement: stmt,
                issued_at: 100,
                policy_digest: [0u8; 32],
                expires_at: 200,
            };
            sign_event(&body, k).encode()
        };

        let mut log = ClaimLog::new();

        // EmptyAuthor
        prop_assert_eq!(
            log.append(&registry, &make_claim("", &subject, b"x".to_vec(), &key)),
            Err(ClaimError::EmptyAuthor)
        );
        // EmptySubject
        prop_assert_eq!(
            log.append(&registry, &make_claim(&author, "", b"x".to_vec(), &key)),
            Err(ClaimError::EmptySubject)
        );
        // EmptyStatement
        prop_assert_eq!(
            log.append(&registry, &make_claim(&author, &subject, Vec::new(), &key)),
            Err(ClaimError::EmptyStatement)
        );
        // StatementTooLarge
        let big_len = MAX_STATEMENT_BYTES + extra_len;
        prop_assert_eq!(
            log.append(&registry, &make_claim(&author, &subject, vec![b'a'; big_len], &key)),
            Err(ClaimError::StatementTooLarge {
                len: big_len,
                max: MAX_STATEMENT_BYTES,
            })
        );
        // UnboundKey (identity exists in registry, key is not bound)
        let unbound_res = log.append(&registry, &make_claim(&author, &subject, b"ok".to_vec(), &unbound_key));
        prop_assert!(matches!(
            unbound_res,
            Err(ClaimError::Binding(BindingError::UnboundKey { .. }))
        ), "expected UnboundKey");
        // BadSignature (flip last byte of signature)
        let mut bad_sig = make_claim(&author, &subject, b"ok".to_vec(), &key);
        let last = bad_sig.len() - 1;
        bad_sig[last] ^= 0x01;
        prop_assert_eq!(
            log.append(&registry, &bad_sig),
            Err(ClaimError::Binding(BindingError::BadSignature))
        );
        prop_assert_eq!(log.len(), 0);

        // Admit valid claim, then verify SubjectMismatch on reply.
        prop_assert_eq!(
            log.append(&registry, &make_claim(&author, &subject, b"ok".to_vec(), &key)),
            Ok(claim_id)
        );
        let mismatched_reply = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: author.clone(),
            author_key: key.verifying_key().to_bytes(),
            subject: other_subject.clone(),
            in_reply_to: Some(claim_id),
            statement: b"reply".to_vec(),
            issued_at: 101,
            policy_digest: [0u8; 32],
            expires_at: 200,
        };
        prop_assert_eq!(
            log.append(&registry, &sign_event(&mismatched_reply, &key).encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: subject,
                reply_subject: other_subject,
            })
        );
        prop_assert_eq!(log.len(), 1);
    }
}
