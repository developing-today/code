//! Property-based tests for `id_sync::federation::slices::b27_claim_log`
//! (Refs #10231, #9110).
//!
//! Covers wire-format round-tripping and strict framing, field/size
//! validation precedence, B05 signer-binding enforcement, reply-chain
//! target/subject invariants, append-only deduplication, observability
//! summaries, and reputation-neutral evidence emission.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::{BindingError, BindingRegistry};
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, EventBody, EventId, EventKind, MAX_STATEMENT_BYTES,
    SignedEvent, sign_event,
};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

fn statement_strategy() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=128)
}

fn make_body(
    event_id: EventId,
    kind: EventKind,
    author: String,
    key: &SigningKey,
    subject: String,
    in_reply_to: Option<EventId>,
    statement: Vec<u8>,
    issued_at: u64,
    policy_digest: [u8; 32],
    expires_at: u64,
) -> EventBody {
    EventBody {
        event_id,
        kind,
        author,
        author_key: key.verifying_key().to_bytes(),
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
    fn prop_signed_event_wire_roundtrip_and_strict_framing(
        event_id in any::<[u8; 32]>(),
        is_reply in any::<bool>(),
        reply_target in any::<[u8; 32]>(),
        author in ident_strategy(),
        subject in ident_strategy(),
        statement in prop::collection::vec(any::<u8>(), 0..=256),
        issued_at in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        expires_at in any::<u64>(),
        key_seed in any::<[u8; 32]>(),
        extra_tail in prop::collection::vec(any::<u8>(), 1..=16),
        bad_tag in (0u8..=u8::MAX).prop_filter("tag outside {1, 2}", |tag| *tag != 1 && *tag != 2),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let (kind, in_reply_to) = if is_reply {
            (EventKind::Reply, Some(reply_target))
        } else {
            (EventKind::Claim, None)
        };
        let body = make_body(
            event_id,
            kind,
            author,
            &key,
            subject,
            in_reply_to,
            statement,
            issued_at,
            policy_digest,
            expires_at,
        );
        let signed = sign_event(&body, &key);
        let wire = signed.encode();

        let decoded = SignedEvent::decode(&wire);
        prop_assert_eq!(decoded, Ok(signed));

        let mut with_tail = wire.clone();
        with_tail.extend_from_slice(&extra_tail);
        prop_assert_eq!(SignedEvent::decode(&with_tail), Err(ClaimError::Malformed));

        let truncated = &wire[..wire.len().saturating_sub(1)];
        prop_assert_eq!(SignedEvent::decode(truncated), Err(ClaimError::Malformed));

        let mut bad_domain = wire.clone();
        bad_domain[0] ^= 0x01;
        prop_assert_eq!(SignedEvent::decode(&bad_domain), Err(ClaimError::Malformed));

        let mut unknown_kind = wire;
        let tag_offset = CLAIM_DOMAIN.len().saturating_add(32);
        unknown_kind[tag_offset] = bad_tag;
        prop_assert_eq!(
            SignedEvent::decode(&unknown_kind),
            Err(ClaimError::UnknownKind(bad_tag))
        );
    }

    #[test]
    fn prop_append_enforces_field_and_size_validation_precedence(
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        author in ident_strategy(),
        subject in ident_strategy(),
        key_seed in any::<[u8; 32]>(),
        fill_byte in any::<u8>(),
        overflow_extra in 1usize..=64,
        issued_at in any::<u64>(),
        expires_at in any::<u64>(),
    ) {
        prop_assume!(claim_id != reply_id);
        let key = SigningKey::from_bytes(&key_seed);
        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind(&author, key.verifying_key().to_bytes()).is_ok());

        let mut log = ClaimLog::new();
        let policy = [0xAA; 32];

        let empty_author = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                String::new(),
                &key,
                subject.clone(),
                None,
                vec![fill_byte],
                issued_at,
                policy,
                expires_at,
            ),
            &key,
        );
        prop_assert_eq!(
            log.append(&registry, &empty_author.encode()),
            Err(ClaimError::EmptyAuthor)
        );

        let empty_subject = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                author.clone(),
                &key,
                String::new(),
                None,
                vec![fill_byte],
                issued_at,
                policy,
                expires_at,
            ),
            &key,
        );
        prop_assert_eq!(
            log.append(&registry, &empty_subject.encode()),
            Err(ClaimError::EmptySubject)
        );

        let empty_statement = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                author.clone(),
                &key,
                subject.clone(),
                None,
                Vec::new(),
                issued_at,
                policy,
                expires_at,
            ),
            &key,
        );
        prop_assert_eq!(
            log.append(&registry, &empty_statement.encode()),
            Err(ClaimError::EmptyStatement)
        );

        let oversized_len = MAX_STATEMENT_BYTES.saturating_add(overflow_extra);
        let oversized = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                author.clone(),
                &key,
                subject.clone(),
                None,
                vec![fill_byte; oversized_len],
                issued_at,
                policy,
                expires_at,
            ),
            &key,
        );
        prop_assert_eq!(
            log.append(&registry, &oversized.encode()),
            Err(ClaimError::StatementTooLarge {
                len: oversized_len,
                max: MAX_STATEMENT_BYTES,
            })
        );
        prop_assert!(log.is_empty());

        let max_claim = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                author.clone(),
                &key,
                subject.clone(),
                None,
                vec![fill_byte; MAX_STATEMENT_BYTES],
                issued_at,
                policy,
                expires_at,
            ),
            &key,
        );
        prop_assert_eq!(log.append(&registry, &max_claim.encode()), Ok(claim_id));

        let max_reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                author,
                &key,
                subject,
                Some(claim_id),
                vec![fill_byte ^ 0xFF; MAX_STATEMENT_BYTES],
                issued_at,
                policy,
                expires_at,
            ),
            &key,
        );
        prop_assert_eq!(log.append(&registry, &max_reply.encode()), Ok(reply_id));
        prop_assert_eq!(log.len(), 2);
    }

    #[test]
    fn prop_append_enforces_b05_binding_before_signature_and_rejects_tamper(
        event_id in any::<[u8; 32]>(),
        author_a in ident_strategy(),
        author_b in ident_strategy(),
        unknown_author in ident_strategy(),
        subject in ident_strategy(),
        statement in statement_strategy(),
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_unbound in any::<[u8; 32]>(),
        sig_flip_idx in 0usize..64,
    ) {
        prop_assume!(author_a != author_b);
        prop_assume!(unknown_author != author_a && unknown_author != author_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let key_unbound = SigningKey::from_bytes(&seed_unbound);
        prop_assume!(key_a.verifying_key().to_bytes() != key_b.verifying_key().to_bytes());
        prop_assume!(key_unbound.verifying_key().to_bytes() != key_a.verifying_key().to_bytes());
        prop_assume!(key_unbound.verifying_key().to_bytes() != key_b.verifying_key().to_bytes());

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind(&author_a, key_a.verifying_key().to_bytes()).is_ok());
        prop_assert!(registry.bind(&author_b, key_b.verifying_key().to_bytes()).is_ok());

        let mut log = ClaimLog::new();
        let policy = [0x11; 32];

        let unknown_evt = sign_event(
            &make_body(
                event_id,
                EventKind::Claim,
                unknown_author,
                &key_unbound,
                subject.clone(),
                None,
                statement.clone(),
                10,
                policy,
                20,
            ),
            &key_unbound,
        );
        prop_assert!(matches!(
            log.append(&registry, &unknown_evt.encode()),
            Err(ClaimError::Binding(BindingError::UnboundKey { .. }))
        ), "expected UnboundKey binding error");

        let unbound_evt = sign_event(
            &make_body(
                event_id,
                EventKind::Claim,
                author_a.clone(),
                &key_unbound,
                subject.clone(),
                None,
                statement.clone(),
                10,
                policy,
                20,
            ),
            &key_unbound,
        );
        prop_assert!(matches!(
            log.append(&registry, &unbound_evt.encode()),
            Err(ClaimError::Binding(BindingError::UnboundKey { .. }))
        ), "expected UnboundKey binding error");

        let mismatch_evt = sign_event(
            &make_body(
                event_id,
                EventKind::Claim,
                author_a.clone(),
                &key_b,
                subject.clone(),
                None,
                statement.clone(),
                10,
                policy,
                20,
            ),
            &key_b,
        );
        prop_assert!(matches!(
            log.append(&registry, &mismatch_evt.encode()),
            Err(ClaimError::Binding(BindingError::IdentityMismatch { .. }))
        ), "expected IdentityMismatch binding error");

        let valid_evt = sign_event(
            &make_body(
                event_id,
                EventKind::Claim,
                author_a,
                &key_a,
                subject,
                None,
                statement,
                10,
                policy,
                20,
            ),
            &key_a,
        );
        let mut tampered_wire = valid_evt.encode();
        let sig_start = tampered_wire.len().saturating_sub(64);
        let flip_pos = sig_start.saturating_add(sig_flip_idx);
        tampered_wire[flip_pos] ^= 0x80;
        prop_assert_eq!(
            log.append(&registry, &tampered_wire),
            Err(ClaimError::Binding(BindingError::BadSignature))
        );
        prop_assert!(log.is_empty());
    }

    #[test]
    fn prop_reply_requires_known_target_matching_subject_and_supports_reply_chains(
        claim_id in any::<[u8; 32]>(),
        reply1_id in any::<[u8; 32]>(),
        reply2_id in any::<[u8; 32]>(),
        unknown_target in any::<[u8; 32]>(),
        author_a in ident_strategy(),
        author_b in ident_strategy(),
        subject_a in ident_strategy(),
        subject_b in ident_strategy(),
        stmt_claim in statement_strategy(),
        stmt_reply1 in statement_strategy(),
        stmt_reply2 in statement_strategy(),
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(claim_id != reply1_id && claim_id != reply2_id && reply1_id != reply2_id);
        prop_assume!(unknown_target != claim_id && unknown_target != reply1_id);
        prop_assume!(subject_a != subject_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        prop_assume!(key_a.verifying_key().to_bytes() != key_b.verifying_key().to_bytes());
        prop_assume!(author_a != author_b);

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind(&author_a, key_a.verifying_key().to_bytes()).is_ok());
        prop_assert!(registry.bind(&author_b, key_b.verifying_key().to_bytes()).is_ok());

        let mut log = ClaimLog::new();
        let policy = [0x22; 32];

        let orphan_reply = sign_event(
            &make_body(
                reply1_id,
                EventKind::Reply,
                author_b.clone(),
                &key_b,
                subject_a.clone(),
                Some(unknown_target),
                stmt_reply1.clone(),
                100,
                policy,
                200,
            ),
            &key_b,
        );
        prop_assert_eq!(
            log.append(&registry, &orphan_reply.encode()),
            Err(ClaimError::UnknownTarget(unknown_target))
        );

        let claim = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                author_a.clone(),
                &key_a,
                subject_a.clone(),
                None,
                stmt_claim,
                100,
                policy,
                200,
            ),
            &key_a,
        );
        prop_assert_eq!(log.append(&registry, &claim.encode()), Ok(claim_id));

        let wrong_subject_reply = sign_event(
            &make_body(
                reply1_id,
                EventKind::Reply,
                author_b.clone(),
                &key_b,
                subject_b.clone(),
                Some(claim_id),
                stmt_reply1.clone(),
                101,
                policy,
                201,
            ),
            &key_b,
        );
        prop_assert_eq!(
            log.append(&registry, &wrong_subject_reply.encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: subject_a.clone(),
                reply_subject: subject_b,
            })
        );

        let reply1 = sign_event(
            &make_body(
                reply1_id,
                EventKind::Reply,
                author_b,
                &key_b,
                subject_a.clone(),
                Some(claim_id),
                stmt_reply1,
                102,
                policy,
                202,
            ),
            &key_b,
        );
        prop_assert_eq!(log.append(&registry, &reply1.encode()), Ok(reply1_id));

        let reply2 = sign_event(
            &make_body(
                reply2_id,
                EventKind::Reply,
                author_a,
                &key_a,
                subject_a.clone(),
                Some(reply1_id),
                stmt_reply2,
                103,
                policy,
                203,
            ),
            &key_a,
        );
        prop_assert_eq!(log.append(&registry, &reply2.encode()), Ok(reply2_id));

        let replies_to_claim = log.replies_to(&claim_id);
        prop_assert_eq!(replies_to_claim.len(), 1);
        prop_assert_eq!(replies_to_claim[0].body.event_id, reply1_id);

        let replies_to_reply1 = log.replies_to(&reply1_id);
        prop_assert_eq!(replies_to_reply1.len(), 1);
        prop_assert_eq!(replies_to_reply1[0].body.event_id, reply2_id);

        prop_assert_eq!(log.count_for_subject(&subject_a), 3);
    }

    #[test]
    fn prop_append_only_dedup_summary_and_reputation_neutral_evidence(
        entries in prop::collection::vec(
            (0usize..3, 0usize..3, any::<bool>(), statement_strategy(), any::<u64>()),
            1..=6,
        ),
        seed0 in any::<[u8; 32]>(),
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
    ) {
        let keys = [
            SigningKey::from_bytes(&seed0),
            SigningKey::from_bytes(&seed1),
            SigningKey::from_bytes(&seed2),
        ];
        prop_assume!(keys[0].verifying_key().to_bytes() != keys[1].verifying_key().to_bytes());
        prop_assume!(keys[0].verifying_key().to_bytes() != keys[2].verifying_key().to_bytes());
        prop_assume!(keys[1].verifying_key().to_bytes() != keys[2].verifying_key().to_bytes());

        let authors = ["srv-alpha", "srv-beta", "srv-gamma"];
        let subjects = ["peer-one", "peer-two", "peer-three"];

        let mut registry = BindingRegistry::new();
        for (author, key) in authors.iter().zip(keys.iter()) {
            prop_assert!(registry.bind(author, key.verifying_key().to_bytes()).is_ok());
        }

        let mut log = ClaimLog::new();
        let mut admitted_ids: Vec<EventId> = Vec::new();
        let mut admitted_subjects: Vec<&str> = Vec::new();
        let mut expected_claims = 0usize;
        let mut expected_replies = 0usize;
        let mut expected_authors = BTreeSet::new();
        let mut expected_subjects = BTreeSet::new();

        for (idx, (author_idx, subject_idx, want_reply, stmt, ts)) in
            entries.into_iter().enumerate()
        {
            let mut event_id = [0u8; 32];
            let idx_bytes = (idx as u64).to_be_bytes();
            event_id[..8].copy_from_slice(&idx_bytes);
            event_id[8] = 0x5A;

            let (kind, in_reply_to, subject) = if want_reply && !admitted_ids.is_empty() {
                let target_pos = idx % admitted_ids.len();
                expected_replies = expected_replies.saturating_add(1);
                (
                    EventKind::Reply,
                    Some(admitted_ids[target_pos]),
                    admitted_subjects[target_pos],
                )
            } else {
                expected_claims = expected_claims.saturating_add(1);
                (EventKind::Claim, None, subjects[subject_idx])
            };

            let author = authors[author_idx];
            let key = &keys[author_idx];
            let signed = sign_event(
                &make_body(
                    event_id,
                    kind,
                    author.to_owned(),
                    key,
                    subject.to_owned(),
                    in_reply_to,
                    stmt,
                    ts,
                    [0x33; 32],
                    ts.saturating_add(60),
                ),
                key,
            );
            let wire = signed.encode();

            prop_assert_eq!(log.append(&registry, &wire), Ok(event_id));
            prop_assert_eq!(
                log.append(&registry, &wire),
                Err(ClaimError::DuplicateId(event_id))
            );

            admitted_ids.push(event_id);
            admitted_subjects.push(subject);
            expected_authors.insert(author);
            expected_subjects.insert(subject);
        }

        prop_assert_eq!(log.len(), admitted_ids.len());
        prop_assert!(!log.is_empty());

        let logged_ids: Vec<EventId> = log.iter().map(|event| event.body.event_id).collect();
        prop_assert_eq!(&logged_ids, &admitted_ids);
        for id in &admitted_ids {
            prop_assert!(log.contains(id));
            prop_assert!(log.get(id).is_some());
        }

        let summary = log.summary();
        prop_assert_eq!(summary.total_events, admitted_ids.len());
        prop_assert_eq!(summary.claims, expected_claims);
        prop_assert_eq!(summary.replies, expected_replies);
        prop_assert_eq!(summary.distinct_authors, expected_authors.len());
        prop_assert_eq!(summary.distinct_subjects, expected_subjects.len());

        let evidence: Vec<_> = log.evidence().collect();
        prop_assert_eq!(evidence.len(), log.len());
        for (ev, logged) in evidence.iter().zip(log.iter()) {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
            prop_assert_eq!(ev.event_id, logged.body.event_id);
            prop_assert_eq!(ev.kind, logged.body.kind);
            prop_assert_eq!(&ev.author, &logged.body.author);
            prop_assert_eq!(&ev.subject, &logged.body.subject);
        }
    }
}
