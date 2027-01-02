//! Property-based audit tests for [`id_sync::federation::slices::b27_claim_log`].
//!
//! Covers [`EventBody`]/[`SignedEvent`] canonical encoding and wire-framing
//! error paths, [`ClaimLog::append`] validation boundaries (empty fields,
//! [`MAX_STATEMENT_BYTES`], unknown reply targets, subject mismatch, duplicate
//! IDs, and B05 signer binding), append-only reply-chain admission order,
//! [`ClaimLogSummary`] accounting, and reputation [`Evidence`] neutrality.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, ClaimLogSummary, EventBody, EventId, EventKind,
    MAX_STATEMENT_BYTES, SignedEvent, sign_event,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_server_id(prefix: &'static str) -> impl Strategy<Value = String> {
    (0u16..=1_024).prop_map(move |n| format!("{prefix}-{n}"))
}

fn arb_statement() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=96)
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

    /// `SignedEvent::encode` / `SignedEvent::decode` round-trips losslessly
    /// for claims and replies, and rejects trailing bytes, truncated wire
    /// frames, altered domain prefixes, and unknown kind tags.
    #[test]
    fn signed_event_round_trip_and_framing_rejections(
        seed in arb_bytes32(),
        event_id in arb_bytes32(),
        reply_target in arb_bytes32(),
        is_reply in any::<bool>(),
        author in arb_server_id("author"),
        subject in arb_server_id("subject"),
        statement in arb_statement(),
        issued_at in any::<u64>(),
        policy_digest in arb_bytes32(),
        expires_at in any::<u64>(),
        bad_tag in 3u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let body = make_body(
            event_id,
            if is_reply { EventKind::Reply } else { EventKind::Claim },
            author,
            key.verifying_key().to_bytes(),
            subject,
            if is_reply { Some(reply_target) } else { None },
            statement,
            issued_at,
            policy_digest,
            expires_at,
        );
        let signed = sign_event(&body, &key);
        let wire = signed.encode();

        let decoded = SignedEvent::decode(&wire)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(decoded, signed);

        let mut trailing = wire.clone();
        trailing.push(0xAA);
        prop_assert_eq!(SignedEvent::decode(&trailing), Err(ClaimError::Malformed));

        let truncated = &wire[..wire.len() - 1];
        prop_assert_eq!(SignedEvent::decode(truncated), Err(ClaimError::Malformed));

        let mut bad_domain = wire.clone();
        bad_domain[0] ^= 0xFF;
        prop_assert_eq!(SignedEvent::decode(&bad_domain), Err(ClaimError::Malformed));

        let mut bad_kind = wire;
        bad_kind[CLAIM_DOMAIN.len() + 32] = bad_tag;
        prop_assert_eq!(
            SignedEvent::decode(&bad_kind),
            Err(ClaimError::UnknownKind(bad_tag))
        );
    }

    /// `ClaimLog::append` enforces exact `MAX_STATEMENT_BYTES` equality for
    /// both claims and replies, rejects empty required fields, unknown targets,
    /// subject mismatches, and duplicate IDs without mutating log state.
    #[test]
    fn claim_log_validation_boundaries_and_error_paths(
        alice_seed in arb_bytes32(),
        bob_seed in arb_bytes32(),
        claim_id in arb_bytes32(),
        reply_id in arb_bytes32(),
        unknown_id in arb_bytes32(),
        oversized_id in arb_bytes32(),
        policy_digest in arb_bytes32(),
        issued_at in 1u64..=1_000_000,
        fill_byte in any::<u8>(),
    ) {
        prop_assume!(alice_seed != bob_seed);
        prop_assume!(claim_id != reply_id && claim_id != unknown_id && reply_id != unknown_id);
        prop_assume!(oversized_id != claim_id && oversized_id != reply_id);

        let alice_key = SigningKey::from_bytes(&alice_seed);
        let bob_key = SigningKey::from_bytes(&bob_seed);
        let alice_pk = alice_key.verifying_key().to_bytes();
        let bob_pk = bob_key.verifying_key().to_bytes();
        prop_assume!(alice_pk != bob_pk);

        let mut registry = BindingRegistry::new();
        registry
            .bind("srv-alice", alice_pk)
            .map_err(|err| TestCaseError::fail(format!("bind alice failed: {err}")))?;
        registry
            .bind("srv-bob", bob_pk)
            .map_err(|err| TestCaseError::fail(format!("bind bob failed: {err}")))?;

        let mut log = ClaimLog::new();

        // Empty author, subject, and statement are rejected before binding/insertion.
        let empty_author = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                String::new(),
                alice_pk,
                "srv-bob".to_owned(),
                None,
                vec![fill_byte],
                issued_at,
                policy_digest,
                issued_at + 100,
            ),
            &alice_key,
        );
        prop_assert_eq!(log.append(&registry, &empty_author.encode()), Err(ClaimError::EmptyAuthor));

        let empty_subject = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                "srv-alice".to_owned(),
                alice_pk,
                String::new(),
                None,
                vec![fill_byte],
                issued_at,
                policy_digest,
                issued_at + 100,
            ),
            &alice_key,
        );
        prop_assert_eq!(log.append(&registry, &empty_subject.encode()), Err(ClaimError::EmptySubject));

        let empty_stmt = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                "srv-alice".to_owned(),
                alice_pk,
                "srv-bob".to_owned(),
                None,
                Vec::new(),
                issued_at,
                policy_digest,
                issued_at + 100,
            ),
            &alice_key,
        );
        prop_assert_eq!(log.append(&registry, &empty_stmt.encode()), Err(ClaimError::EmptyStatement));

        // Oversized statement (> MAX_STATEMENT_BYTES) fails with exact length.
        let too_large = sign_event(
            &make_body(
                oversized_id,
                EventKind::Claim,
                "srv-alice".to_owned(),
                alice_pk,
                "srv-bob".to_owned(),
                None,
                vec![fill_byte; MAX_STATEMENT_BYTES + 1],
                issued_at,
                policy_digest,
                issued_at + 100,
            ),
            &alice_key,
        );
        prop_assert_eq!(
            log.append(&registry, &too_large.encode()),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + 1,
                max: MAX_STATEMENT_BYTES,
            })
        );
        prop_assert!(log.is_empty());

        // Exact MAX_STATEMENT_BYTES claim succeeds.
        let max_claim = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                "srv-alice".to_owned(),
                alice_pk,
                "srv-bob".to_owned(),
                None,
                vec![fill_byte; MAX_STATEMENT_BYTES],
                issued_at,
                policy_digest,
                issued_at + 100,
            ),
            &alice_key,
        );
        let max_claim_wire = max_claim.encode();
        prop_assert_eq!(log.append(&registry, &max_claim_wire), Ok(claim_id));

        // Re-appending the same event_id yields DuplicateId and preserves len.
        prop_assert_eq!(
            log.append(&registry, &max_claim_wire),
            Err(ClaimError::DuplicateId(claim_id))
        );
        prop_assert_eq!(log.len(), 1);

        // Reply targeting unknown event is rejected.
        let orphan_reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                "srv-bob".to_owned(),
                bob_pk,
                "srv-bob".to_owned(),
                Some(unknown_id),
                vec![fill_byte],
                issued_at + 1,
                policy_digest,
                issued_at + 100,
            ),
            &bob_key,
        );
        prop_assert_eq!(
            log.append(&registry, &orphan_reply.encode()),
            Err(ClaimError::UnknownTarget(unknown_id))
        );

        // Reply with mismatched subject is rejected.
        let mismatch_reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                "srv-bob".to_owned(),
                bob_pk,
                "srv-charlie".to_owned(),
                Some(claim_id),
                vec![fill_byte],
                issued_at + 1,
                policy_digest,
                issued_at + 100,
            ),
            &bob_key,
        );
        prop_assert_eq!(
            log.append(&registry, &mismatch_reply.encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: "srv-bob".to_owned(),
                reply_subject: "srv-charlie".to_owned(),
            })
        );

        // Exact MAX_STATEMENT_BYTES reply with matching subject succeeds (equal reply size rule).
        let max_reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                "srv-bob".to_owned(),
                bob_pk,
                "srv-bob".to_owned(),
                Some(claim_id),
                vec![fill_byte; MAX_STATEMENT_BYTES],
                issued_at + 2,
                policy_digest,
                issued_at + 100,
            ),
            &bob_key,
        );
        prop_assert_eq!(log.append(&registry, &max_reply.encode()), Ok(reply_id));
        prop_assert_eq!(log.len(), 2);
    }

    /// B05 signer binding rejects unbound identities, mismatched signing keys,
    /// and tampered signatures while keeping the log unchanged.
    #[test]
    fn claim_log_enforces_b05_binding_and_signature_integrity(
        alice_seed in arb_bytes32(),
        impostor_seed in arb_bytes32(),
        event_id in arb_bytes32(),
        statement in arb_statement(),
        policy_digest in arb_bytes32(),
        issued_at in 1u64..=1_000_000,
    ) {
        prop_assume!(alice_seed != impostor_seed);
        let alice_key = SigningKey::from_bytes(&alice_seed);
        let impostor_key = SigningKey::from_bytes(&impostor_seed);
        let alice_pk = alice_key.verifying_key().to_bytes();
        let impostor_pk = impostor_key.verifying_key().to_bytes();
        prop_assume!(alice_pk != impostor_pk);

        let mut registry = BindingRegistry::new();
        registry
            .bind("srv-alice", alice_pk)
            .map_err(|err| TestCaseError::fail(format!("bind alice failed: {err}")))?;

        let mut log = ClaimLog::new();

        // Unbound author fails with Binding error.
        let unbound = sign_event(
            &make_body(
                event_id,
                EventKind::Claim,
                "srv-unknown".to_owned(),
                impostor_pk,
                "srv-bob".to_owned(),
                None,
                statement.clone(),
                issued_at,
                policy_digest,
                issued_at + 100,
            ),
            &impostor_key,
        );
        prop_assert!(matches!(
            log.append(&registry, &unbound.encode()),
            Err(ClaimError::Binding(_))
        ));

        // Impostor key claiming alice's identity fails with Binding error.
        let wrong_key = sign_event(
            &make_body(
                event_id,
                EventKind::Claim,
                "srv-alice".to_owned(),
                impostor_pk,
                "srv-bob".to_owned(),
                None,
                statement.clone(),
                issued_at,
                policy_digest,
                issued_at + 100,
            ),
            &impostor_key,
        );
        prop_assert!(matches!(
            log.append(&registry, &wrong_key.encode()),
            Err(ClaimError::Binding(_))
        ));

        // Validly bound event with tampered signature byte fails with Binding error.
        let mut tampered = sign_event(
            &make_body(
                event_id,
                EventKind::Claim,
                "srv-alice".to_owned(),
                alice_pk,
                "srv-bob".to_owned(),
                None,
                statement,
                issued_at,
                policy_digest,
                issued_at + 100,
            ),
            &alice_key,
        );
        tampered.signature[0] ^= 0x01;
        prop_assert!(matches!(
            log.append(&registry, &tampered.encode()),
            Err(ClaimError::Binding(_))
        ));
        prop_assert!(log.is_empty());
    }

    /// Multi-step claim + reply + reply-to-reply correction chains preserve
    /// admission order, lookup helpers, `ClaimLogSummary` counts, and neutral
    /// reputation `Evidence` invariants.
    #[test]
    fn claim_log_reply_chain_summary_and_neutral_evidence(
        alice_seed in arb_bytes32(),
        bob_seed in arb_bytes32(),
        claim_id in arb_bytes32(),
        reply_id in arb_bytes32(),
        correction_id in arb_bytes32(),
        claim_stmt in arb_statement(),
        reply_stmt in arb_statement(),
        corr_stmt in arb_statement(),
        policy_digest in arb_bytes32(),
        issued_at in 1u64..=1_000_000,
    ) {
        prop_assume!(alice_seed != bob_seed);
        prop_assume!(claim_id != reply_id && reply_id != correction_id && claim_id != correction_id);

        let alice_key = SigningKey::from_bytes(&alice_seed);
        let bob_key = SigningKey::from_bytes(&bob_seed);
        let alice_pk = alice_key.verifying_key().to_bytes();
        let bob_pk = bob_key.verifying_key().to_bytes();
        prop_assume!(alice_pk != bob_pk);

        let mut registry = BindingRegistry::new();
        registry
            .bind("srv-alice", alice_pk)
            .map_err(|err| TestCaseError::fail(format!("bind alice failed: {err}")))?;
        registry
            .bind("srv-bob", bob_pk)
            .map_err(|err| TestCaseError::fail(format!("bind bob failed: {err}")))?;

        let mut log = ClaimLog::new();
        let claim = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                "srv-alice".to_owned(),
                alice_pk,
                "srv-bob".to_owned(),
                None,
                claim_stmt,
                issued_at,
                policy_digest,
                issued_at + 100,
            ),
            &alice_key,
        );
        let reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                "srv-bob".to_owned(),
                bob_pk,
                "srv-bob".to_owned(),
                Some(claim_id),
                reply_stmt,
                issued_at + 1,
                policy_digest,
                issued_at + 100,
            ),
            &bob_key,
        );
        let correction = sign_event(
            &make_body(
                correction_id,
                EventKind::Reply,
                "srv-alice".to_owned(),
                alice_pk,
                "srv-bob".to_owned(),
                Some(reply_id),
                corr_stmt,
                issued_at + 2,
                policy_digest,
                issued_at + 100,
            ),
            &alice_key,
        );

        prop_assert_eq!(log.append(&registry, &claim.encode()), Ok(claim_id));
        prop_assert_eq!(log.append(&registry, &reply.encode()), Ok(reply_id));
        prop_assert_eq!(log.append(&registry, &correction.encode()), Ok(correction_id));

        let ordered_ids: Vec<EventId> = log.iter().map(|ev| ev.body.event_id).collect();
        prop_assert_eq!(ordered_ids, vec![claim_id, reply_id, correction_id]);
        prop_assert!(log.contains(&claim_id));
        prop_assert!(log.contains(&reply_id));
        prop_assert!(log.contains(&correction_id));
        prop_assert_eq!(log.get(&claim_id), Some(&claim));
        prop_assert_eq!(log.count_for_subject("srv-bob"), 3);
        prop_assert_eq!(log.count_for_subject("srv-alice"), 0);
        prop_assert_eq!(log.replies_to(&claim_id).len(), 1);
        prop_assert_eq!(log.replies_to(&reply_id).len(), 1);
        prop_assert!(log.replies_to(&correction_id).is_empty());

        prop_assert_eq!(
            log.summary(),
            ClaimLogSummary {
                total_events: 3,
                claims: 1,
                replies: 2,
                distinct_authors: 2,
                distinct_subjects: 1,
            }
        );

        let evidence: Vec<_> = log.evidence().collect();
        prop_assert_eq!(evidence.len(), 3);
        for item in evidence {
            prop_assert!(!item.alters_reputation_score());
            prop_assert_eq!(item.reputation_delta(), 0);
        }
    }
}
