//! Property-based tests for `id_sync::federation::slices::b27_claim_log`.
//!
//! Covers canonical wire round-trips, corruption and unknown-kind rejection,
//! claim/reply admission invariants, reputation-neutral evidence projection,
//! observability summaries, and B05 signer-binding/validation error paths.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, key_fingerprint,
};
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, EventBody, EventId, EventKind, MAX_STATEMENT_BYTES,
    SignedEvent, sign_event,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = EventId> {
    prop::array::uniform32(any::<u8>())
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

fn make_body(
    event_id: EventId,
    kind: EventKind,
    author: String,
    author_key: [u8; 32],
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn wire_codec_roundtrip_and_corruption_rejection(
        event_id in arb_id(),
        is_reply in any::<bool>(),
        reply_target in arb_id(),
        author in arb_ident(),
        subject in arb_ident(),
        statement in prop::collection::vec(any::<u8>(), 0..=128),
        issued_at in any::<u64>(),
        policy_digest in arb_id(),
        expires_at in any::<u64>(),
        seed in arb_id(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
        bad_tag in any::<u8>().prop_filter("tag outside claim/reply", |t| *t != 1 && *t != 2),
    ) {
        let signing = SigningKey::from_bytes(&seed);
        let author_key = signing.verifying_key().to_bytes();
        let (kind, in_reply_to) = if is_reply {
            (EventKind::Reply, Some(reply_target))
        } else {
            (EventKind::Claim, None)
        };
        let body = make_body(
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
        );
        let signed = sign_event(&body, &signing);
        let wire = signed.encode();

        let decoded = SignedEvent::decode(&wire);
        prop_assert_eq!(decoded, Ok(signed));

        let mut with_trailing = wire.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(SignedEvent::decode(&with_trailing), Err(ClaimError::Malformed));

        let mut bad_domain = wire.clone();
        if let Some(first) = bad_domain.first_mut() {
            *first ^= 0xff;
        }
        prop_assert_eq!(SignedEvent::decode(&bad_domain), Err(ClaimError::Malformed));

        let mut bad_kind_wire = wire;
        let tag_index = CLAIM_DOMAIN.len() + 32;
        if let Some(tag_slot) = bad_kind_wire.get_mut(tag_index) {
            *tag_slot = bad_tag;
        }
        prop_assert_eq!(
            SignedEvent::decode(&bad_kind_wire),
            Err(ClaimError::UnknownKind(bad_tag))
        );
    }

    #[test]
    fn claim_reply_admission_evidence_and_summary_invariants(
        claim_id in arb_id(),
        reply_id in arb_id(),
        author in arb_ident(),
        reply_author in arb_ident(),
        subject in arb_ident(),
        claim_stmt in prop::collection::vec(any::<u8>(), 1..=MAX_STATEMENT_BYTES),
        reply_stmt in prop::collection::vec(any::<u8>(), 1..=MAX_STATEMENT_BYTES),
        claim_seed in arb_id(),
        reply_seed in arb_id(),
        issued_at in any::<u64>(),
        policy_digest in arb_id(),
        expires_at in any::<u64>(),
    ) {
        prop_assume!(claim_id != reply_id);
        prop_assume!(claim_seed != reply_seed);

        let claim_key = SigningKey::from_bytes(&claim_seed);
        let reply_key = SigningKey::from_bytes(&reply_seed);

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind(&author, claim_key.verifying_key().to_bytes()).is_ok());
        prop_assert!(registry.bind(&reply_author, reply_key.verifying_key().to_bytes()).is_ok());

        let claim_body = make_body(
            claim_id,
            EventKind::Claim,
            author.clone(),
            claim_key.verifying_key().to_bytes(),
            subject.clone(),
            None,
            claim_stmt,
            issued_at,
            policy_digest,
            expires_at,
        );
        let claim_wire = sign_event(&claim_body, &claim_key).encode();

        let reply_body = make_body(
            reply_id,
            EventKind::Reply,
            reply_author.clone(),
            reply_key.verifying_key().to_bytes(),
            subject.clone(),
            Some(claim_id),
            reply_stmt,
            issued_at.saturating_add(1),
            policy_digest,
            expires_at,
        );
        let reply_wire = sign_event(&reply_body, &reply_key).encode();

        let mut log = ClaimLog::new();
        prop_assert_eq!(log.append(&registry, &claim_wire), Ok(claim_id));
        prop_assert_eq!(log.append(&registry, &reply_wire), Ok(reply_id));

        prop_assert_eq!(log.len(), 2);
        prop_assert!(!log.is_empty());
        prop_assert!(log.contains(&claim_id));
        prop_assert!(log.contains(&reply_id));
        prop_assert_eq!(log.count_for_subject(&subject), 2);
        prop_assert_eq!(log.replies_to(&claim_id).len(), 1);

        let summary = log.summary();
        prop_assert_eq!(summary.total_events, 2);
        prop_assert_eq!(summary.claims, 1);
        prop_assert_eq!(summary.replies, 1);
        prop_assert_eq!(summary.distinct_subjects, 1);
        let expected_authors = if author == reply_author { 1 } else { 2 };
        prop_assert_eq!(summary.distinct_authors, expected_authors);

        let evidence: Vec<_> = log.evidence().collect();
        prop_assert_eq!(evidence.len(), 2);
        for ev in &evidence {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }

        prop_assert_eq!(
            log.append(&registry, &claim_wire),
            Err(ClaimError::DuplicateId(claim_id))
        );
        prop_assert_eq!(log.len(), 2);
    }

    #[test]
    fn validation_binding_and_reply_gating_errors(
        claim_id in arb_id(),
        reply_id in arb_id(),
        missing_id in arb_id(),
        author in arb_ident(),
        subject in arb_ident(),
        other_subject in arb_ident(),
        seed in arb_id(),
        extra_bytes in 1usize..=64,
        policy_digest in arb_id(),
    ) {
        prop_assume!(claim_id != reply_id);
        prop_assume!(missing_id != claim_id);
        prop_assume!(subject != other_subject);

        let signing = SigningKey::from_bytes(&seed);
        let pub_bytes = signing.verifying_key().to_bytes();

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind(&author, pub_bytes).is_ok());

        let mut log = ClaimLog::new();

        // Empty author
        let empty_author = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                String::new(),
                pub_bytes,
                subject.clone(),
                None,
                vec![1],
                10,
                policy_digest,
                20,
            ),
            &signing,
        )
        .encode();
        prop_assert_eq!(log.append(&registry, &empty_author), Err(ClaimError::EmptyAuthor));

        // Empty subject
        let empty_subject = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                author.clone(),
                pub_bytes,
                String::new(),
                None,
                vec![1],
                10,
                policy_digest,
                20,
            ),
            &signing,
        )
        .encode();
        prop_assert_eq!(log.append(&registry, &empty_subject), Err(ClaimError::EmptySubject));

        // Empty statement
        let empty_stmt = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                author.clone(),
                pub_bytes,
                subject.clone(),
                None,
                Vec::new(),
                10,
                policy_digest,
                20,
            ),
            &signing,
        )
        .encode();
        prop_assert_eq!(log.append(&registry, &empty_stmt), Err(ClaimError::EmptyStatement));

        // Oversized statement
        let oversized_len = MAX_STATEMENT_BYTES + extra_bytes;
        let oversized = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                author.clone(),
                pub_bytes,
                subject.clone(),
                None,
                vec![0xaa; oversized_len],
                10,
                policy_digest,
                20,
            ),
            &signing,
        )
        .encode();
        prop_assert_eq!(
            log.append(&registry, &oversized),
            Err(ClaimError::StatementTooLarge {
                len: oversized_len,
                max: MAX_STATEMENT_BYTES,
            })
        );

        // Reply to unknown target
        let unknown_reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                author.clone(),
                pub_bytes,
                subject.clone(),
                Some(missing_id),
                vec![2],
                11,
                policy_digest,
                20,
            ),
            &signing,
        )
        .encode();
        prop_assert_eq!(
            log.append(&registry, &unknown_reply),
            Err(ClaimError::UnknownTarget(missing_id))
        );

        // Unbound key fails closed before signature acceptance: the
        // registry resolves the key first, so an empty registry reports
        // UnboundKey (b05 verify_bound_signature check order).
        let valid_claim = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                author.clone(),
                pub_bytes,
                subject.clone(),
                None,
                vec![3],
                10,
                policy_digest,
                20,
            ),
            &signing,
        )
        .encode();
        let empty_registry = BindingRegistry::new();
        prop_assert_eq!(
            log.append(&empty_registry, &valid_claim),
            Err(ClaimError::Binding(BindingError::UnboundKey {
                key_fingerprint: key_fingerprint(&pub_bytes)
            }))
        );

        // Tampered signature byte fails with BadSignature
        let mut tampered = valid_claim.clone();
        if let Some(last) = tampered.last_mut() {
            *last ^= 0x01;
        }
        prop_assert_eq!(
            log.append(&registry, &tampered),
            Err(ClaimError::Binding(BindingError::BadSignature))
        );

        // Admit valid claim, then verify mismatched-subject reply is rejected
        prop_assert_eq!(log.append(&registry, &valid_claim), Ok(claim_id));
        let bad_subject_reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                author,
                pub_bytes,
                other_subject.clone(),
                Some(claim_id),
                vec![4],
                12,
                policy_digest,
                20,
            ),
            &signing,
        )
        .encode();
        prop_assert_eq!(
            log.append(&registry, &bad_subject_reply),
            Err(ClaimError::SubjectMismatch {
                target_subject: subject,
                reply_subject: other_subject,
            })
        );
    }
}
