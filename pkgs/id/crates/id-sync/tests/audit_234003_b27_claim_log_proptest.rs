#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent,
    sign_event,
};
use proptest::prelude::*;

fn arb_body_with_key(
    key: &SigningKey,
    kind: EventKind,
    in_reply_to: Option<[u8; 32]>,
    event_id: [u8; 32],
    author: String,
    subject: String,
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
    fn signed_event_wire_round_trip_and_trailing_bytes_rejected(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        target_id in any::<[u8; 32]>(),
        is_reply in any::<bool>(),
        author in "[a-z0-9._-]{1,24}",
        subject in "[a-z0-9._-]{1,24}",
        statement in prop::collection::vec(any::<u8>(), 1..=128),
        issued_at in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        expires_at in any::<u64>(),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let (kind, in_reply_to) = if is_reply {
            (EventKind::Reply, Some(target_id))
        } else {
            (EventKind::Claim, None)
        };
        let body = arb_body_with_key(
            &key,
            kind,
            in_reply_to,
            event_id,
            author,
            subject,
            statement,
            issued_at,
            policy_digest,
            expires_at,
        );
        let canonical = body.canonical_bytes();
        prop_assert!(canonical.starts_with(CLAIM_DOMAIN));

        let signed = sign_event(&body, &key);
        let wire = signed.encode();
        let decoded = SignedEvent::decode(&wire).unwrap();
        prop_assert_eq!(&decoded, &signed);

        let mut extended = wire;
        extended.extend_from_slice(&trailing);
        prop_assert_eq!(SignedEvent::decode(&extended), Err(ClaimError::Malformed));
    }

    #[test]
    fn decode_rejects_unknown_kind_tags_and_never_panics(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        bad_tag in any::<u8>().prop_filter("not valid kind tag", |&t| t != 1 && t != 2),
        arbitrary in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        let _ = SignedEvent::decode(&arbitrary);

        let key = SigningKey::from_bytes(&seed);
        let body = arb_body_with_key(
            &key,
            EventKind::Claim,
            None,
            event_id,
            "server-a".to_owned(),
            "server-b".to_owned(),
            b"statement".to_vec(),
            100,
            [3; 32],
            200,
        );
        let mut wire = sign_event(&body, &key).encode();
        let tag_offset = CLAIM_DOMAIN.len() + 32;
        wire[tag_offset] = bad_tag;
        prop_assert_eq!(SignedEvent::decode(&wire), Err(ClaimError::UnknownKind(bad_tag)));
    }

    #[test]
    fn append_admits_bound_claim_and_reply_and_tracks_evidence_and_summary(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        author_a in "[a-z0-9-]{1,16}",
        author_b in "[a-z0-9-]{1,16}",
        subject in "[a-z0-9-]{1,16}",
        stmt_claim in prop::collection::vec(any::<u8>(), 1..=64),
        stmt_reply in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        prop_assume!(claim_id != reply_id);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        prop_assume!(key_a.verifying_key().to_bytes() != key_b.verifying_key().to_bytes());

        let mut reg = BindingRegistry::new();
        reg.bind(&author_a, key_a.verifying_key().to_bytes()).unwrap();
        reg.bind(&author_b, key_b.verifying_key().to_bytes()).unwrap();

        let claim_body = arb_body_with_key(
            &key_a,
            EventKind::Claim,
            None,
            claim_id,
            author_a.clone(),
            subject.clone(),
            stmt_claim,
            10,
            [1; 32],
            100,
        );
        let claim_wire = sign_event(&claim_body, &key_a).encode();

        let reply_body = arb_body_with_key(
            &key_b,
            EventKind::Reply,
            Some(claim_id),
            reply_id,
            author_b.clone(),
            subject.clone(),
            stmt_reply,
            20,
            [2; 32],
            200,
        );
        let reply_wire = sign_event(&reply_body, &key_b).encode();

        let mut log = ClaimLog::new();
        prop_assert!(log.is_empty());

        prop_assert_eq!(log.append(&reg, &claim_wire), Ok(claim_id));
        prop_assert_eq!(log.append(&reg, &reply_wire), Ok(reply_id));
        prop_assert_eq!(log.len(), 2);
        prop_assert!(log.contains(&claim_id));
        prop_assert!(log.contains(&reply_id));
        prop_assert_eq!(log.count_for_subject(&subject), 2);
        prop_assert_eq!(log.replies_to(&claim_id).len(), 1);
        prop_assert_eq!(log.replies_to(&claim_id)[0].body.event_id, reply_id);

        // Duplicate id is refused without mutating log.
        prop_assert_eq!(log.append(&reg, &claim_wire), Err(ClaimError::DuplicateId(claim_id)));
        prop_assert_eq!(log.len(), 2);

        let summary = log.summary();
        prop_assert_eq!(summary.total_events, 2);
        prop_assert_eq!(summary.claims, 1);
        prop_assert_eq!(summary.replies, 1);
        prop_assert_eq!(summary.distinct_subjects, 1);
        let expected_authors = if author_a == author_b { 1 } else { 2 };
        prop_assert_eq!(summary.distinct_authors, expected_authors);

        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    #[test]
    fn append_rejects_empty_fields_and_oversized_statements(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        extra_bytes in 1_usize..=64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut reg = BindingRegistry::new();
        reg.bind("author", key.verifying_key().to_bytes()).unwrap();
        let mut log = ClaimLog::new();

        let empty_author = arb_body_with_key(
            &key, EventKind::Claim, None, event_id, String::new(), "subj".to_owned(), b"x".to_vec(), 1, [0; 32], 2,
        );
        prop_assert_eq!(log.append(&reg, &sign_event(&empty_author, &key).encode()), Err(ClaimError::EmptyAuthor));

        let empty_subject = arb_body_with_key(
            &key, EventKind::Claim, None, event_id, "author".to_owned(), String::new(), b"x".to_vec(), 1, [0; 32], 2,
        );
        prop_assert_eq!(log.append(&reg, &sign_event(&empty_subject, &key).encode()), Err(ClaimError::EmptySubject));

        let empty_stmt = arb_body_with_key(
            &key, EventKind::Claim, None, event_id, "author".to_owned(), "subj".to_owned(), Vec::new(), 1, [0; 32], 2,
        );
        prop_assert_eq!(log.append(&reg, &sign_event(&empty_stmt, &key).encode()), Err(ClaimError::EmptyStatement));

        let oversized_len = MAX_STATEMENT_BYTES + extra_bytes;
        let big_stmt = arb_body_with_key(
            &key, EventKind::Claim, None, event_id, "author".to_owned(), "subj".to_owned(), vec![b'a'; oversized_len], 1, [0; 32], 2,
        );
        prop_assert_eq!(
            log.append(&reg, &sign_event(&big_stmt, &key).encode()),
            Err(ClaimError::StatementTooLarge { len: oversized_len, max: MAX_STATEMENT_BYTES })
        );
        prop_assert!(log.is_empty());
    }

    #[test]
    fn append_rejects_unknown_reply_target_and_subject_mismatch(
        seed in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        missing_target in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
    ) {
        prop_assume!(claim_id != missing_target && claim_id != reply_id);
        let key = SigningKey::from_bytes(&seed);
        let mut reg = BindingRegistry::new();
        reg.bind("author", key.verifying_key().to_bytes()).unwrap();
        let mut log = ClaimLog::new();

        let claim = arb_body_with_key(
            &key, EventKind::Claim, None, claim_id, "author".to_owned(), "subj-a".to_owned(), b"claim".to_vec(), 1, [0; 32], 2,
        );
        log.append(&reg, &sign_event(&claim, &key).encode()).unwrap();

        let orphan_reply = arb_body_with_key(
            &key, EventKind::Reply, Some(missing_target), reply_id, "author".to_owned(), "subj-a".to_owned(), b"reply".to_vec(), 2, [0; 32], 3,
        );
        prop_assert_eq!(
            log.append(&reg, &sign_event(&orphan_reply, &key).encode()),
            Err(ClaimError::UnknownTarget(missing_target))
        );

        let wrong_subject = arb_body_with_key(
            &key, EventKind::Reply, Some(claim_id), reply_id, "author".to_owned(), "subj-b".to_owned(), b"reply".to_vec(), 2, [0; 32], 3,
        );
        prop_assert_eq!(
            log.append(&reg, &sign_event(&wrong_subject, &key).encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: "subj-a".to_owned(),
                reply_subject: "subj-b".to_owned(),
            })
        );
        prop_assert_eq!(log.len(), 1);
    }

    #[test]
    fn append_rejects_unbound_key_and_tampered_signature(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        sig_idx in 0_usize..64,
        bit_mask in 1_u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let body = arb_body_with_key(
            &key, EventKind::Claim, None, event_id, "author".to_owned(), "subj".to_owned(), b"claim".to_vec(), 1, [0; 32], 2,
        );
        let signed = sign_event(&body, &key);
        let empty_reg = BindingRegistry::new();
        let mut log = ClaimLog::new();

        prop_assert!(matches!(
            log.append(&empty_reg, &signed.encode()),
            Err(ClaimError::Binding(_))
        ));

        let mut reg = BindingRegistry::new();
        reg.bind("author", key.verifying_key().to_bytes()).unwrap();
        let mut forged = signed;
        forged.signature[sig_idx] ^= bit_mask;
        prop_assert!(matches!(
            log.append(&reg, &forged.encode()),
            Err(ClaimError::Binding(_))
        ));
        prop_assert!(log.is_empty());
    }
}
