//! Property-based tests for `id_sync::federation::slices::b27_claim_log`
//! (Refs #10231, Refs #9110).
//!
//! Verifies wire encode/decode round-tripping for signed claims and replies,
//! append-only log admission with B05 signer bindings, zero-reputation-delta
//! evidence invariants, duplicate-id rejection, and validation of oversized,
//! empty, unknown-target, subject-mismatch, and unbound submissions.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent,
    sign_event,
};
use proptest::prelude::*;

fn ascii_id() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::char::range('a', 'z'), 3..14)
        .prop_map(|chars| format!("srv-{}", chars.into_iter().collect::<String>()))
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
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn signed_event_encode_decode_round_trips_for_claims_and_replies(
        seed in 1u8..250,
        event_id in proptest::array::uniform32(any::<u8>()),
        target_id in proptest::array::uniform32(any::<u8>()),
        policy_digest in proptest::array::uniform32(any::<u8>()),
        author in ascii_id(),
        subject in ascii_id(),
        statement in proptest::collection::vec(any::<u8>(), 1..64),
        issued_at in 1u64..1_000_000,
        ttl in 1u64..100_000,
    ) {
        prop_assert_eq!(CLAIM_DOMAIN, b"id-sync/b27-claim/v1");
        let signing = SigningKey::from_bytes(&[seed; 32]);
        let pubkey = signing.verifying_key().to_bytes();

        let claim_body = make_body(
            event_id,
            EventKind::Claim,
            author.clone(),
            pubkey,
            subject.clone(),
            None,
            statement.clone(),
            issued_at,
            policy_digest,
            issued_at + ttl,
        );
        let claim_signed = sign_event(&claim_body, &signing);
        let decoded_claim = SignedEvent::decode(&claim_signed.encode())
            .map_err(|err| TestCaseError::fail(format!("claim decode failed: {err}")))?;
        prop_assert_eq!(decoded_claim, claim_signed);

        let reply_body = make_body(
            event_id,
            EventKind::Reply,
            author,
            pubkey,
            subject,
            Some(target_id),
            statement,
            issued_at + 1,
            policy_digest,
            issued_at + ttl,
        );
        let reply_signed = sign_event(&reply_body, &signing);
        let decoded_reply = SignedEvent::decode(&reply_signed.encode())
            .map_err(|err| TestCaseError::fail(format!("reply decode failed: {err}")))?;
        prop_assert_eq!(decoded_reply, reply_signed);
    }

    #[test]
    fn claim_log_admits_claim_and_reply_and_preserves_evidence_invariants(
        author_seed in 1u8..120,
        subject_seed in 121u8..240,
        claim_id in proptest::array::uniform32(any::<u8>()),
        reply_id in proptest::array::uniform32(any::<u8>()),
        policy_digest in proptest::array::uniform32(any::<u8>()),
        author in ascii_id(),
        subject in ascii_id(),
        claim_stmt in proptest::collection::vec(any::<u8>(), 1..64),
        reply_stmt in proptest::collection::vec(any::<u8>(), 1..64),
        issued_at in 100u64..100_000,
    ) {
        prop_assume!(author != subject);
        prop_assume!(claim_id != reply_id);

        let author_key = SigningKey::from_bytes(&[author_seed; 32]);
        let subject_key = SigningKey::from_bytes(&[subject_seed; 32]);

        let mut registry = BindingRegistry::new();
        registry
            .bind(&author, author_key.verifying_key().to_bytes())
            .map_err(|err| TestCaseError::fail(format!("bind author failed: {err}")))?;
        registry
            .bind(&subject, subject_key.verifying_key().to_bytes())
            .map_err(|err| TestCaseError::fail(format!("bind subject failed: {err}")))?;

        let mut log = ClaimLog::new();
        prop_assert!(log.is_empty());

        let claim = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                author,
                author_key.verifying_key().to_bytes(),
                subject.clone(),
                None,
                claim_stmt,
                issued_at,
                policy_digest,
                issued_at + 3_600,
            ),
            &author_key,
        );
        let claim_wire = claim.encode();
        let appended_claim = log
            .append(&registry, &claim_wire)
            .map_err(|err| TestCaseError::fail(format!("append claim failed: {err}")))?;
        prop_assert_eq!(appended_claim, claim_id);
        prop_assert!(log.contains(&claim_id));
        prop_assert_eq!(log.len(), 1);
        prop_assert_eq!(log.count_for_subject(&subject), 1);

        // Duplicate event id is refused.
        let dup = log.append(&registry, &claim_wire);
        prop_assert!(matches!(dup, Err(ClaimError::DuplicateId(id)) if id == claim_id));

        // Accused subject exercises right of reply referencing claim_id.
        let reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                subject.clone(),
                subject_key.verifying_key().to_bytes(),
                subject,
                Some(claim_id),
                reply_stmt,
                issued_at + 10,
                policy_digest,
                issued_at + 3_600,
            ),
            &subject_key,
        );
        let appended_reply = log
            .append(&registry, &reply.encode())
            .map_err(|err| TestCaseError::fail(format!("append reply failed: {err}")))?;
        prop_assert_eq!(appended_reply, reply_id);
        prop_assert_eq!(log.replies_to(&claim_id).len(), 1);

        let summary = log.summary();
        prop_assert_eq!(summary.total_events, 2);
        prop_assert_eq!(summary.claims, 1);
        prop_assert_eq!(summary.replies, 1);
        prop_assert_eq!(summary.distinct_authors, 2);
        prop_assert_eq!(summary.distinct_subjects, 1);

        // Every evidence record must never unilaterally move reputation scores.
        let evidence: Vec<_> = log.evidence().collect();
        prop_assert_eq!(evidence.len(), 2);
        for item in evidence {
            prop_assert!(!item.alters_reputation_score());
            prop_assert_eq!(item.reputation_delta(), 0);
        }
    }

    #[test]
    fn claim_log_rejects_oversized_empty_unknown_target_subject_mismatch_and_unbound(
        seed in 1u8..200,
        other_seed in 201u8..250,
        claim_id in proptest::array::uniform32(any::<u8>()),
        reply_id in proptest::array::uniform32(any::<u8>()),
        missing_id in proptest::array::uniform32(any::<u8>()),
        author in ascii_id(),
        subject in ascii_id(),
        wrong_subject in ascii_id(),
    ) {
        prop_assume!(subject != wrong_subject);
        prop_assume!(claim_id != missing_id && reply_id != claim_id);

        let key = SigningKey::from_bytes(&[seed; 32]);
        let unbound_key = SigningKey::from_bytes(&[other_seed; 32]);
        let mut registry = BindingRegistry::new();
        registry
            .bind(&author, key.verifying_key().to_bytes())
            .map_err(|err| TestCaseError::fail(format!("bind failed: {err}")))?;

        let mut log = ClaimLog::new();

        // 1. Empty statement refused.
        let empty_ev = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                author.clone(),
                key.verifying_key().to_bytes(),
                subject.clone(),
                None,
                Vec::new(),
                10,
                [0u8; 32],
                100,
            ),
            &key,
        );
        prop_assert!(matches!(
            log.append(&registry, &empty_ev.encode()),
            Err(ClaimError::EmptyStatement)
        ));

        // 2. Oversized statement refused.
        let oversized = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                author.clone(),
                key.verifying_key().to_bytes(),
                subject.clone(),
                None,
                vec![b'x'; MAX_STATEMENT_BYTES + 1],
                10,
                [0u8; 32],
                100,
            ),
            &key,
        );
        let oversized_refused = matches!(
            log.append(&registry, &oversized.encode()),
            Err(ClaimError::StatementTooLarge { .. })
        );
        prop_assert!(oversized_refused);

        // 3. Unbound key refused.
        let unbound_ev = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                author.clone(),
                unbound_key.verifying_key().to_bytes(),
                subject.clone(),
                None,
                b"valid".to_vec(),
                10,
                [0u8; 32],
                100,
            ),
            &unbound_key,
        );
        prop_assert!(log.append(&registry, &unbound_ev.encode()).is_err());

        // 4. Reply to unknown target refused.
        let unknown_reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                author.clone(),
                key.verifying_key().to_bytes(),
                subject.clone(),
                Some(missing_id),
                b"reply".to_vec(),
                12,
                [0u8; 32],
                100,
            ),
            &key,
        );
        prop_assert!(matches!(
            log.append(&registry, &unknown_reply.encode()),
            Err(ClaimError::UnknownTarget(id)) if id == missing_id
        ));

        // 5. Append valid claim, then verify subject mismatch on reply is refused.
        let valid_claim = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                author.clone(),
                key.verifying_key().to_bytes(),
                subject,
                None,
                b"evidence".to_vec(),
                10,
                [0u8; 32],
                100,
            ),
            &key,
        );
        log.append(&registry, &valid_claim.encode())
            .map_err(|err| TestCaseError::fail(format!("valid claim append failed: {err}")))?;

        let mismatched_reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                author,
                key.verifying_key().to_bytes(),
                wrong_subject,
                Some(claim_id),
                b"wrong subject".to_vec(),
                15,
                [0u8; 32],
                100,
            ),
            &key,
        );
        let mismatch_refused = matches!(
            log.append(&registry, &mismatched_reply.encode()),
            Err(ClaimError::SubjectMismatch { .. })
        );
        prop_assert!(mismatch_refused);
    }
}
