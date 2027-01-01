//! Property-based tests for `id_sync::federation::slices::b27_claim_log`.
//!
//! Covers `SignedEvent` canonical wire codec round-trips and rejection paths
//! (`Malformed`, `UnknownKind`), and `ClaimLog::append` validation, binding,
//! same-subject reply enforcement, and duplicate rejection.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent,
    sign_event,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #[test]
    fn signed_event_encode_decode_roundtrip_and_rejects_corruption(
        seed in 1u8..=250u8,
        event_id in any::<[u8; 32]>(),
        is_reply in any::<bool>(),
        target_id in any::<[u8; 32]>(),
        author in "[a-z0-9_-]{1,12}",
        subject in "[a-z0-9_-]{1,12}",
        statement in prop::collection::vec(any::<u8>(), 1..=64),
        issued_at in 0u64..=1_000_000u64,
        ttl in 1u64..=100_000u64,
        policy_digest in any::<[u8; 32]>(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
        domain_flip_idx in 0usize..CLAIM_DOMAIN.len(),
        unknown_kind in 3u8..=255u8,
    ) {
        let sk = signing_key(seed);
        let (kind, in_reply_to) = if is_reply {
            (EventKind::Reply, Some(target_id))
        } else {
            (EventKind::Claim, None)
        };
        prop_assert!(EventKind::ALL.contains(&kind));
        prop_assert!(!kind.as_str().is_empty());

        let body = EventBody {
            event_id,
            kind,
            author,
            author_key: sk.verifying_key().to_bytes(),
            subject,
            in_reply_to,
            statement,
            issued_at,
            policy_digest,
            expires_at: issued_at + ttl,
        };
        prop_assert!(body.canonical_bytes().starts_with(CLAIM_DOMAIN));

        let signed = sign_event(&body, &sk);
        let wire = signed.encode();

        // 1. Canonical round-trip succeeds.
        prop_assert_eq!(SignedEvent::decode(&wire), Ok(signed));

        // 2. Trailing bytes are rejected as Malformed.
        let mut with_trailing = wire.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(SignedEvent::decode(&with_trailing), Err(ClaimError::Malformed));

        // 3. Truncation is rejected as Malformed.
        prop_assert_eq!(
            SignedEvent::decode(&wire[..wire.len() - 1]),
            Err(ClaimError::Malformed)
        );

        // 4. Corrupted domain prefix is rejected as Malformed.
        let mut bad_domain = wire.clone();
        bad_domain[domain_flip_idx] ^= 0xFF;
        prop_assert_eq!(SignedEvent::decode(&bad_domain), Err(ClaimError::Malformed));

        // 5. Unknown kind tag at CLAIM_DOMAIN.len() + 32 yields UnknownKind.
        let tag_offset = CLAIM_DOMAIN.len() + 32;
        let mut bad_kind = wire;
        bad_kind[tag_offset] = unknown_kind;
        prop_assert_eq!(
            SignedEvent::decode(&bad_kind),
            Err(ClaimError::UnknownKind(unknown_kind))
        );
    }

    #[test]
    fn claim_log_append_enforces_validation_reply_subject_and_dedup(
        author_seed in 1u8..100u8,
        replier_seed in 101u8..200u8,
        author in "[a-z][a-z0-9]{1,8}",
        replier in "[a-z][a-z0-9]{1,8}",
        subject in "[a-z][a-z0-9]{1,8}",
        other_subject in "[a-z][a-z0-9]{1,8}",
        claim_stmt in prop::collection::vec(any::<u8>(), 1..=32),
        reply_stmt in prop::collection::vec(any::<u8>(), 1..=32),
        claim_id_byte in 1u8..100u8,
        reply_id_byte in 101u8..200u8,
    ) {
        prop_assume!(author != replier);
        prop_assume!(subject != other_subject);

        let author_sk = signing_key(author_seed);
        let replier_sk = signing_key(replier_seed);
        let author_vk = author_sk.verifying_key().to_bytes();
        let replier_vk = replier_sk.verifying_key().to_bytes();

        let mut reg = BindingRegistry::new();
        prop_assert_eq!(reg.bind(&author, author_vk), Ok(()));
        prop_assert_eq!(reg.bind(&replier, replier_vk), Ok(()));

        let mut log = ClaimLog::new();
        prop_assert!(log.is_empty());

        let claim_id = [claim_id_byte; 32];
        let reply_id = [reply_id_byte; 32];

        // Validation guards: EmptyAuthor, EmptySubject, EmptyStatement, StatementTooLarge.
        let empty_author = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: String::new(),
            author_key: author_vk,
            subject: subject.clone(),
            in_reply_to: None,
            statement: claim_stmt.clone(),
            issued_at: 10,
            policy_digest: [1u8; 32],
            expires_at: 100,
        };
        prop_assert_eq!(
            log.append(&reg, &sign_event(&empty_author, &author_sk).encode()),
            Err(ClaimError::EmptyAuthor)
        );

        let empty_subject = EventBody {
            author: author.clone(),
            subject: String::new(),
            ..empty_author.clone()
        };
        prop_assert_eq!(
            log.append(&reg, &sign_event(&empty_subject, &author_sk).encode()),
            Err(ClaimError::EmptySubject)
        );

        let empty_stmt = EventBody {
            author: author.clone(),
            subject: subject.clone(),
            statement: Vec::new(),
            ..empty_author.clone()
        };
        prop_assert_eq!(
            log.append(&reg, &sign_event(&empty_stmt, &author_sk).encode()),
            Err(ClaimError::EmptyStatement)
        );

        let huge_stmt = EventBody {
            author: author.clone(),
            subject: subject.clone(),
            statement: vec![0xAB; MAX_STATEMENT_BYTES + 1],
            ..empty_author
        };
        prop_assert_eq!(
            log.append(&reg, &sign_event(&huge_stmt, &author_sk).encode()),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + 1,
                max: MAX_STATEMENT_BYTES,
            })
        );

        // Reply targeting an unknown claim fails with UnknownTarget.
        let early_reply = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: replier.clone(),
            author_key: replier_vk,
            subject: subject.clone(),
            in_reply_to: Some(claim_id),
            statement: reply_stmt.clone(),
            issued_at: 20,
            policy_digest: [1u8; 32],
            expires_at: 200,
        };
        prop_assert_eq!(
            log.append(&reg, &sign_event(&early_reply, &replier_sk).encode()),
            Err(ClaimError::UnknownTarget(claim_id))
        );
        prop_assert!(log.is_empty());

        // Appending the valid claim succeeds; re-appending fails with DuplicateId.
        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author,
            author_key: author_vk,
            subject: subject.clone(),
            in_reply_to: None,
            statement: claim_stmt,
            issued_at: 10,
            policy_digest: [1u8; 32],
            expires_at: 100,
        };
        let signed_claim = sign_event(&claim_body, &author_sk);
        let claim_wire = signed_claim.encode();
        prop_assert_eq!(log.append(&reg, &claim_wire), Ok(claim_id));
        prop_assert_eq!(log.len(), 1);
        prop_assert_eq!(log.get(&claim_id), Some(&signed_claim));
        prop_assert_eq!(
            log.append(&reg, &claim_wire),
            Err(ClaimError::DuplicateId(claim_id))
        );

        // Reply naming a different subject is refused with SubjectMismatch.
        let wrong_subj_reply = EventBody {
            subject: other_subject.clone(),
            ..early_reply.clone()
        };
        prop_assert_eq!(
            log.append(&reg, &sign_event(&wrong_subj_reply, &replier_sk).encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: subject,
                reply_subject: other_subject,
            })
        );

        // Valid reply with matching subject succeeds and appears in evidence().
        prop_assert_eq!(
            log.append(&reg, &sign_event(&early_reply, &replier_sk).encode()),
            Ok(reply_id)
        );
        prop_assert_eq!(log.len(), 2);
        prop_assert_eq!(log.evidence().count(), 2);
    }
}
