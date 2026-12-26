//! Property-based tests for `id_sync::federation::slices::b27_claim_log` (Refs #10231).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::{BindingError, BindingRegistry};
use id_sync::federation::slices::b27_claim_log::{
    ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent, sign_event,
};
use proptest::prelude::*;

fn signing_key(seed_byte: u8, salt: u8) -> SigningKey {
    let mut seed = [0u8; 32];
    seed[0] = seed_byte;
    seed[1] = salt;
    seed[31] = seed_byte ^ salt ^ 0x7E;
    SigningKey::from_bytes(&seed)
}

fn id32(seed: u8, tag: u8) -> [u8; 32] {
    let mut out = [seed; 32];
    out[0] = seed;
    out[31] = tag;
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn signed_event_wire_encode_decode_round_trip_and_trailing_byte_rejection(
        author_seed in any::<u8>(),
        event_seed in any::<u8>(),
        is_reply in any::<bool>(),
        statement in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in 0u64..100_000,
        expires_at in 0u64..100_000,
    ) {
        let key = signing_key(author_seed, 1);
        let body = EventBody {
            event_id: id32(event_seed, 1),
            kind: if is_reply { EventKind::Reply } else { EventKind::Claim },
            author: "peer-author".to_string(),
            author_key: key.verifying_key().to_bytes(),
            subject: "peer-subject".to_string(),
            in_reply_to: is_reply.then(|| id32(event_seed, 2)),
            statement,
            issued_at,
            policy_digest: [0xAB; 32],
            expires_at,
        };
        let signed = sign_event(&body, &key);
        let wire = signed.encode();

        let decoded = SignedEvent::decode(&wire).unwrap();
        prop_assert_eq!(decoded, signed);

        // Trailing bytes fail closed as Malformed.
        let mut with_extra = wire.clone();
        with_extra.push(0x00);
        prop_assert_eq!(SignedEvent::decode(&with_extra), Err(ClaimError::Malformed));

        // Truncated wire fails closed as Malformed.
        if !wire.is_empty() {
            prop_assert_eq!(SignedEvent::decode(&wire[..wire.len() - 1]), Err(ClaimError::Malformed));
        }
    }

    #[test]
    fn claim_log_append_reply_right_of_reply_and_evidence_invariants(
        seed in any::<u8>(),
        claim_stmt in prop::collection::vec(any::<u8>(), 1..64),
        reply_stmt in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let accuser = signing_key(seed, 10);
        let accused = signing_key(seed, 20);
        let unbound = signing_key(seed, 30);

        let mut registry = BindingRegistry::new();
        registry.bind("srv-a", accuser.verifying_key().to_bytes()).unwrap();
        registry.bind("srv-b", accused.verifying_key().to_bytes()).unwrap();

        let mut log = ClaimLog::new();
        let claim_id = id32(seed, 1);
        let reply_id = id32(seed, 2);

        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: "srv-a".to_string(),
            author_key: accuser.verifying_key().to_bytes(),
            subject: "srv-b".to_string(),
            in_reply_to: None,
            statement: claim_stmt,
            issued_at: 100,
            policy_digest: [0x11; 32],
            expires_at: 10_000,
        };
        let claim_wire = sign_event(&claim_body, &accuser).encode();

        // Unbound key fails closed before signature check.
        let mut unbound_body = claim_body.clone();
        unbound_body.author = "srv-c".to_string();
        unbound_body.author_key = unbound.verifying_key().to_bytes();
        let unbound_wire = sign_event(&unbound_body, &unbound).encode();
        // Production B05 resolves the *key* first: a key bound to no
        // identity fails as UnboundKey (UnknownIdentity is for a claimed
        // identity with no binding, which this key-first order does not
        // reach for an unbound key).
        prop_assert!(matches!(
            log.append(&registry, &unbound_wire),
            Err(ClaimError::Binding(BindingError::UnboundKey { .. }))
        ), "expected UnboundKey");

        // Valid claim appends cleanly.
        prop_assert_eq!(log.append(&registry, &claim_wire), Ok(claim_id));
        prop_assert!(log.contains(&claim_id));

        // Duplicate event id fails closed.
        prop_assert_eq!(log.append(&registry, &claim_wire), Err(ClaimError::DuplicateId(claim_id)));

        // Reply naming unknown target fails UnknownTarget.
        let bad_target_reply = EventBody {
            event_id: id32(seed, 9),
            kind: EventKind::Reply,
            author: "srv-b".to_string(),
            author_key: accused.verifying_key().to_bytes(),
            subject: "srv-b".to_string(),
            in_reply_to: Some(id32(seed, 99)),
            statement: reply_stmt.clone(),
            issued_at: 105,
            policy_digest: [0x11; 32],
            expires_at: 10_000,
        };
        prop_assert_eq!(
            log.append(&registry, &sign_event(&bad_target_reply, &accused).encode()),
            Err(ClaimError::UnknownTarget(id32(seed, 99)))
        );

        // Reply naming wrong subject fails SubjectMismatch.
        let wrong_subj_reply = EventBody {
            event_id: id32(seed, 8),
            kind: EventKind::Reply,
            author: "srv-b".to_string(),
            author_key: accused.verifying_key().to_bytes(),
            subject: "srv-other".to_string(),
            in_reply_to: Some(claim_id),
            statement: reply_stmt.clone(),
            issued_at: 106,
            policy_digest: [0x11; 32],
            expires_at: 10_000,
        };
        prop_assert!(matches!(
            log.append(&registry, &sign_event(&wrong_subj_reply, &accused).encode()),
            Err(ClaimError::SubjectMismatch { .. })
        ), "expected SubjectMismatch");

        // Valid reply by accused attaches to claim and preserves summary + non-verdict evidence.
        let reply_body = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: "srv-b".to_string(),
            author_key: accused.verifying_key().to_bytes(),
            subject: "srv-b".to_string(),
            in_reply_to: Some(claim_id),
            statement: reply_stmt,
            issued_at: 110,
            policy_digest: [0x11; 32],
            expires_at: 10_000,
        };
        prop_assert_eq!(log.append(&registry, &sign_event(&reply_body, &accused).encode()), Ok(reply_id));

        let sum = log.summary();
        prop_assert_eq!(sum.total_events, 2);
        prop_assert_eq!(sum.claims, 1);
        prop_assert_eq!(sum.replies, 1);
        prop_assert_eq!(sum.distinct_authors, 2);
        prop_assert_eq!(sum.distinct_subjects, 1);
        prop_assert_eq!(log.count_for_subject("srv-b"), 2);
        prop_assert_eq!(log.replies_to(&claim_id).len(), 1);

        // Evidence never automatically alters reputation score.
        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }

        // Oversized statement fails StatementTooLarge.
        let big_body = EventBody {
            event_id: id32(seed, 7),
            kind: EventKind::Claim,
            author: "srv-a".to_string(),
            author_key: accuser.verifying_key().to_bytes(),
            subject: "srv-b".to_string(),
            in_reply_to: None,
            statement: vec![0x41; MAX_STATEMENT_BYTES + 1],
            issued_at: 120,
            policy_digest: [0x11; 32],
            expires_at: 10_000,
        };
        prop_assert_eq!(
            log.append(&registry, &sign_event(&big_body, &accuser).encode()),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + 1,
                max: MAX_STATEMENT_BYTES,
            })
        );
    }
}
