//! Property-based audit suite for `id_sync::federation::slices::b27_claim_log`
//! (Run 158, Refs #10231).
//!
//! Covers `SignedEvent` wire round-trip and trailing/truncated/unknown-tag rejection,
//! `ClaimLog::append` validation boundaries (empty fields, `MAX_STATEMENT_BYTES`,
//! signature binding, duplicate IDs), reply target/subject enforcement, summary and
//! query consistency, and reputation-neutral `Evidence` guarantees.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent,
    sign_event,
};
use proptest::prelude::*;

fn make_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn bind_key(
    registry: &mut BindingRegistry,
    identity: &str,
    vk: [u8; 32],
) -> Result<(), TestCaseError> {
    registry
        .bind(identity, vk)
        .map_err(|err| TestCaseError::fail(format!("failed to bind {identity}: {err:?}")))
}

#[allow(clippy::too_many_arguments)]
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
    fn signed_event_wire_roundtrip_and_malformed_rejection(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        target_id in any::<[u8; 32]>(),
        is_reply in any::<bool>(),
        author in "[a-z0-9_-]{1,16}",
        subject in "[a-z0-9_-]{1,16}",
        statement in prop::collection::vec(any::<u8>(), 1..=64),
        issued_at in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        expires_at in any::<u64>(),
        extra_byte in any::<u8>(),
        bad_tag in 3_u8..=u8::MAX,
    ) {
        let key = make_key(seed);
        let vk = key.verifying_key().to_bytes();
        let (kind, in_reply_to) = if is_reply {
            (EventKind::Reply, Some(target_id))
        } else {
            (EventKind::Claim, None)
        };
        let body = make_body(
            event_id,
            kind,
            author,
            vk,
            subject,
            in_reply_to,
            statement,
            issued_at,
            policy_digest,
            expires_at,
        );
        let signed = sign_event(&body, &key);
        let wire = signed.encode();

        prop_assert!(wire.starts_with(CLAIM_DOMAIN));
        prop_assert_eq!(SignedEvent::decode(&wire), Ok(signed));

        // Trailing bytes must be rejected as Malformed.
        let mut with_trailing = wire.clone();
        with_trailing.push(extra_byte);
        prop_assert_eq!(SignedEvent::decode(&with_trailing), Err(ClaimError::Malformed));

        // Truncation must be rejected as Malformed.
        prop_assert_eq!(
            SignedEvent::decode(&wire[..wire.len() - 1]),
            Err(ClaimError::Malformed)
        );

        // Corrupting the kind tag byte must yield UnknownKind(bad_tag).
        let tag_pos = CLAIM_DOMAIN.len() + 32;
        let mut bad_wire = wire;
        bad_wire[tag_pos] = bad_tag;
        prop_assert_eq!(
            SignedEvent::decode(&bad_wire),
            Err(ClaimError::UnknownKind(bad_tag))
        );
    }

    #[test]
    fn claim_log_enforces_field_size_binding_and_duplicate_boundaries(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        other_id in any::<[u8; 32]>(),
        author in "[a-z0-9_-]{1,16}",
        subject in "[a-z0-9_-]{1,16}",
        policy_digest in any::<[u8; 32]>(),
        fill_byte in any::<u8>(),
    ) {
        prop_assume!(event_id != other_id);
        let key = make_key(seed);
        let vk = key.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        bind_key(&mut registry, &author, vk)?;

        let mut log = ClaimLog::new();
        prop_assert!(log.is_empty());

        // Empty author, subject, and statement must be refused.
        let empty_author = sign_event(
            &make_body(
                event_id,
                EventKind::Claim,
                String::new(),
                vk,
                subject.clone(),
                None,
                vec![fill_byte],
                10,
                policy_digest,
                100,
            ),
            &key,
        );
        prop_assert_eq!(
            log.append(&registry, &empty_author.encode()),
            Err(ClaimError::EmptyAuthor)
        );

        let empty_subject = sign_event(
            &make_body(
                event_id,
                EventKind::Claim,
                author.clone(),
                vk,
                String::new(),
                None,
                vec![fill_byte],
                10,
                policy_digest,
                100,
            ),
            &key,
        );
        prop_assert_eq!(
            log.append(&registry, &empty_subject.encode()),
            Err(ClaimError::EmptySubject)
        );

        let empty_stmt = sign_event(
            &make_body(
                event_id,
                EventKind::Claim,
                author.clone(),
                vk,
                subject.clone(),
                None,
                Vec::new(),
                10,
                policy_digest,
                100,
            ),
            &key,
        );
        prop_assert_eq!(
            log.append(&registry, &empty_stmt.encode()),
            Err(ClaimError::EmptyStatement)
        );

        // Statement exceeding MAX_STATEMENT_BYTES must fail with StatementTooLarge.
        let oversized = sign_event(
            &make_body(
                event_id,
                EventKind::Claim,
                author.clone(),
                vk,
                subject.clone(),
                None,
                vec![fill_byte; MAX_STATEMENT_BYTES + 1],
                10,
                policy_digest,
                100,
            ),
            &key,
        );
        prop_assert_eq!(
            log.append(&registry, &oversized.encode()),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + 1,
                max: MAX_STATEMENT_BYTES,
            })
        );

        // Exact MAX_STATEMENT_BYTES boundary must succeed.
        let max_valid = sign_event(
            &make_body(
                event_id,
                EventKind::Claim,
                author.clone(),
                vk,
                subject.clone(),
                None,
                vec![fill_byte; MAX_STATEMENT_BYTES],
                10,
                policy_digest,
                100,
            ),
            &key,
        );

        // Flipping a signature byte must fail with Binding(_).
        let mut tampered = max_valid.clone();
        tampered.signature[0] ^= 0xFF;
        prop_assert!(matches!(
            log.append(&registry, &tampered.encode()),
            Err(ClaimError::Binding(_))
        ));

        let wire_valid = max_valid.encode();
        prop_assert_eq!(log.append(&registry, &wire_valid), Ok(event_id));
        prop_assert!(log.contains(&event_id));
        prop_assert_eq!(log.len(), 1);

        // Re-appending the same event_id must fail with DuplicateId.
        prop_assert_eq!(
            log.append(&registry, &wire_valid),
            Err(ClaimError::DuplicateId(event_id))
        );

        // Unbound author must fail with Binding(_).
        let unbound = sign_event(
            &make_body(
                other_id,
                EventKind::Claim,
                format!("{author}-unbound"),
                vk,
                subject,
                None,
                vec![fill_byte],
                11,
                policy_digest,
                100,
            ),
            &key,
        );
        prop_assert!(matches!(
            log.append(&registry, &unbound.encode()),
            Err(ClaimError::Binding(_))
        ));
    }

    #[test]
    fn reply_chains_enforce_target_subject_summary_and_reputation_neutrality(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        correction_id in any::<[u8; 32]>(),
        missing_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        stmt_claim in prop::collection::vec(any::<u8>(), 1..=32),
        stmt_reply in prop::collection::vec(any::<u8>(), 1..=32),
        stmt_corr in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        prop_assume!(claim_id != reply_id);
        prop_assume!(claim_id != correction_id);
        prop_assume!(reply_id != correction_id);
        prop_assume!(missing_id != claim_id && missing_id != reply_id && missing_id != correction_id);

        let key_a = make_key(seed_a);
        let key_b = make_key(seed_b);
        let vk_a = key_a.verifying_key().to_bytes();
        let vk_b = key_b.verifying_key().to_bytes();

        let mut registry = BindingRegistry::new();
        bind_key(&mut registry, "server-a", vk_a)?;
        bind_key(&mut registry, "server-b", vk_b)?;

        let mut log = ClaimLog::new();

        // Reply before target exists must fail with UnknownTarget.
        let orphan_reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                "server-b".to_owned(),
                vk_b,
                "server-b".to_owned(),
                Some(missing_id),
                stmt_reply.clone(),
                20,
                policy_digest,
                200,
            ),
            &key_b,
        );
        prop_assert_eq!(
            log.append(&registry, &orphan_reply.encode()),
            Err(ClaimError::UnknownTarget(missing_id))
        );

        // Append the claim from server-a about server-b.
        let claim = sign_event(
            &make_body(
                claim_id,
                EventKind::Claim,
                "server-a".to_owned(),
                vk_a,
                "server-b".to_owned(),
                None,
                stmt_claim,
                10,
                policy_digest,
                200,
            ),
            &key_a,
        );
        prop_assert_eq!(log.append(&registry, &claim.encode()), Ok(claim_id));

        // Reply naming a different subject must fail with SubjectMismatch.
        let wrong_subject_reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                "server-b".to_owned(),
                vk_b,
                "server-c".to_owned(),
                Some(claim_id),
                stmt_reply.clone(),
                20,
                policy_digest,
                200,
            ),
            &key_b,
        );
        prop_assert_eq!(
            log.append(&registry, &wrong_subject_reply.encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: "server-b".to_owned(),
                reply_subject: "server-c".to_owned(),
            })
        );

        // Valid reply from server-b naming server-b must succeed.
        let reply = sign_event(
            &make_body(
                reply_id,
                EventKind::Reply,
                "server-b".to_owned(),
                vk_b,
                "server-b".to_owned(),
                Some(claim_id),
                stmt_reply,
                20,
                policy_digest,
                200,
            ),
            &key_b,
        );
        prop_assert_eq!(log.append(&registry, &reply.encode()), Ok(reply_id));

        // Correction reply targeting the reply itself must also succeed.
        let correction = sign_event(
            &make_body(
                correction_id,
                EventKind::Reply,
                "server-a".to_owned(),
                vk_a,
                "server-b".to_owned(),
                Some(reply_id),
                stmt_corr,
                30,
                policy_digest,
                200,
            ),
            &key_a,
        );
        prop_assert_eq!(log.append(&registry, &correction.encode()), Ok(correction_id));

        prop_assert_eq!(log.len(), 3);
        prop_assert_eq!(log.count_for_subject("server-b"), 3);
        prop_assert_eq!(log.replies_to(&claim_id).len(), 1);
        prop_assert_eq!(log.replies_to(&reply_id).len(), 1);

        let summary = log.summary();
        prop_assert_eq!(summary.total_events, 3);
        prop_assert_eq!(summary.claims, 1);
        prop_assert_eq!(summary.replies, 2);
        prop_assert_eq!(summary.distinct_authors, 2);
        prop_assert_eq!(summary.distinct_subjects, 1);

        let ev: Vec<_> = log.evidence().collect();
        prop_assert_eq!(ev.len(), 3);
        for item in &ev {
            prop_assert!(!item.alters_reputation_score());
            prop_assert_eq!(item.reputation_delta(), 0);
        }
    }
}
