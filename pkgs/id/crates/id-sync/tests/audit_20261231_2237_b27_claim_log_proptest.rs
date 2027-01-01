//! Property-based audit tests for `id_sync::federation::slices::b27_claim_log`.
//!
//! Covers `EventBody`/`SignedEvent` canonical encoding and decode round-trips,
//! malformed/trailing-byte/unknown-kind rejection, `ClaimLog` append-only
//! admission rules (empty fields, `MAX_STATEMENT_BYTES`, reply targets,
//! subject matching, duplicate IDs, and B05 signer binding), reputation
//! `Evidence` neutrality invariants, and `ClaimLogSummary` accounting.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::{BindingError, BindingRegistry};
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, EventBody, EventId, EventKind, MAX_STATEMENT_BYTES,
    SignedEvent, sign_event,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_non_empty_id(prefix: &'static str) -> impl Strategy<Value = String> {
    (0u16..=512).prop_map(move |n| format!("{prefix}-{n}"))
}

fn arb_statement() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=128)
}

fn key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn make_claim_body(
    event_id: EventId,
    author: String,
    author_key: [u8; 32],
    subject: String,
    statement: Vec<u8>,
    issued_at: u64,
    policy_digest: [u8; 32],
    expires_at: u64,
) -> EventBody {
    EventBody {
        event_id,
        kind: EventKind::Claim,
        author,
        author_key,
        subject,
        in_reply_to: None,
        statement,
        issued_at,
        policy_digest,
        expires_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `SignedEvent::encode` -> `SignedEvent::decode` is a lossless round-trip
    /// for both claims and replies, and rejects trailing bytes and unknown kind tags.
    #[test]
    fn signed_event_wire_round_trip_and_framing_errors(
        seed in arb_bytes32(),
        event_id in arb_bytes32(),
        reply_target in arb_bytes32(),
        is_reply in any::<bool>(),
        author in arb_non_empty_id("srv"),
        subject in arb_non_empty_id("sub"),
        statement in arb_statement(),
        issued_at in any::<u64>(),
        policy_digest in arb_bytes32(),
        expires_at in any::<u64>(),
        bad_tag in 3u8..=u8::MAX,
    ) {
        let key = key_from_seed(seed);
        let body = EventBody {
            event_id,
            kind: if is_reply { EventKind::Reply } else { EventKind::Claim },
            author,
            author_key: key.verifying_key().to_bytes(),
            subject,
            in_reply_to: if is_reply { Some(reply_target) } else { None },
            statement,
            issued_at,
            policy_digest,
            expires_at,
        };
        let signed = sign_event(&body, &key);
        let wire = signed.encode();

        let decoded = SignedEvent::decode(&wire).unwrap();
        prop_assert_eq!(decoded, signed);

        // Trailing bytes are rejected as Malformed.
        let mut with_trailing = wire.clone();
        with_trailing.push(0x00);
        prop_assert_eq!(SignedEvent::decode(&with_trailing), Err(ClaimError::Malformed));

        // Corrupting the kind tag byte right after domain + event_id yields UnknownKind.
        let mut bad_kind = wire;
        let tag_offset = CLAIM_DOMAIN.len() + 32;
        bad_kind[tag_offset] = bad_tag;
        prop_assert_eq!(SignedEvent::decode(&bad_kind), Err(ClaimError::UnknownKind(bad_tag)));
    }

    /// Appending a valid claim followed by a valid reply (and a reply-to-reply
    /// correction) preserves admission order, `get`/`contains`/`replies_to`,
    /// `count_for_subject`, `ClaimLogSummary`, and neutral `Evidence` invariants.
    #[test]
    fn claim_and_reply_append_preserves_summary_and_neutral_evidence(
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

        let alice_key = key_from_seed(alice_seed);
        let bob_key = key_from_seed(bob_seed);
        let alice_pk = alice_key.verifying_key().to_bytes();
        let bob_pk = bob_key.verifying_key().to_bytes();
        prop_assume!(alice_pk != bob_pk);

        let mut registry = BindingRegistry::new();
        registry.bind("server-alice", alice_pk).unwrap();
        registry.bind("server-bob", bob_pk).unwrap();

        let claim_body = make_claim_body(
            claim_id,
            "server-alice".to_owned(),
            alice_pk,
            "server-bob".to_owned(),
            claim_stmt,
            issued_at,
            policy_digest,
            issued_at.saturating_add(3600),
        );
        let claim_wire = sign_event(&claim_body, &alice_key).encode();

        let reply_body = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: "server-bob".to_owned(),
            author_key: bob_pk,
            subject: "server-bob".to_owned(),
            in_reply_to: Some(claim_id),
            statement: reply_stmt,
            issued_at: issued_at.saturating_add(10),
            policy_digest,
            expires_at: issued_at.saturating_add(3600),
        };
        let reply_wire = sign_event(&reply_body, &bob_key).encode();

        let corr_body = EventBody {
            event_id: correction_id,
            kind: EventKind::Reply,
            author: "server-alice".to_owned(),
            author_key: alice_pk,
            subject: "server-bob".to_owned(),
            in_reply_to: Some(reply_id),
            statement: corr_stmt,
            issued_at: issued_at.saturating_add(20),
            policy_digest,
            expires_at: issued_at.saturating_add(3600),
        };
        let corr_wire = sign_event(&corr_body, &alice_key).encode();

        let mut log = ClaimLog::new();
        prop_assert!(log.is_empty());

        prop_assert_eq!(log.append(&registry, &claim_wire), Ok(claim_id));
        // Duplicate claim ID is refused without mutating the log.
        prop_assert_eq!(
            log.append(&registry, &claim_wire),
            Err(ClaimError::DuplicateId(claim_id))
        );

        prop_assert_eq!(log.append(&registry, &reply_wire), Ok(reply_id));
        prop_assert_eq!(log.append(&registry, &corr_wire), Ok(correction_id));

        prop_assert_eq!(log.len(), 3);
        prop_assert!(log.contains(&claim_id));
        prop_assert!(log.contains(&reply_id));
        prop_assert!(log.contains(&correction_id));
        prop_assert_eq!(log.count_for_subject("server-bob"), 3);
        prop_assert_eq!(log.replies_to(&claim_id).len(), 1);
        prop_assert_eq!(log.replies_to(&reply_id).len(), 1);

        let summary = log.summary();
        prop_assert_eq!(summary.total_events, 3);
        prop_assert_eq!(summary.claims, 1);
        prop_assert_eq!(summary.replies, 2);
        prop_assert_eq!(summary.distinct_authors, 2);
        prop_assert_eq!(summary.distinct_subjects, 1);

        // Unilateral evidence never alters reputation scores.
        let evs: Vec<_> = log.evidence().collect();
        prop_assert_eq!(evs.len(), 3);
        for ev in evs {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    /// `ClaimLog::append` rejects empty author/subject/statement, oversized
    /// statements, unknown reply targets, subject mismatches, unbound keys,
    /// and bad signatures without mutating the log.
    #[test]
    fn append_rejects_invalid_fields_binding_and_reply_invariants(
        alice_seed in arb_bytes32(),
        unbound_seed in arb_bytes32(),
        claim_id in arb_bytes32(),
        reply_id in arb_bytes32(),
        missing_target in arb_bytes32(),
        extra_bytes in 1usize..=64,
        flip_byte in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        prop_assume!(alice_seed != unbound_seed);
        prop_assume!(claim_id != reply_id && claim_id != missing_target);

        let alice_key = key_from_seed(alice_seed);
        let unbound_key = key_from_seed(unbound_seed);
        let alice_pk = alice_key.verifying_key().to_bytes();
        let unbound_pk = unbound_key.verifying_key().to_bytes();
        prop_assume!(alice_pk != unbound_pk);

        let mut registry = BindingRegistry::new();
        registry.bind("server-alice", alice_pk).unwrap();

        let mut log = ClaimLog::new();

        // Empty author.
        let empty_author = make_claim_body(claim_id, String::new(), alice_pk, "sub".to_owned(), vec![1], 1, [0; 32], 10);
        prop_assert_eq!(
            log.append(&registry, &sign_event(&empty_author, &alice_key).encode()),
            Err(ClaimError::EmptyAuthor)
        );

        // Empty subject.
        let empty_sub = make_claim_body(claim_id, "server-alice".to_owned(), alice_pk, String::new(), vec![1], 1, [0; 32], 10);
        prop_assert_eq!(
            log.append(&registry, &sign_event(&empty_sub, &alice_key).encode()),
            Err(ClaimError::EmptySubject)
        );

        // Empty statement.
        let empty_stmt = make_claim_body(claim_id, "server-alice".to_owned(), alice_pk, "sub".to_owned(), Vec::new(), 1, [0; 32], 10);
        prop_assert_eq!(
            log.append(&registry, &sign_event(&empty_stmt, &alice_key).encode()),
            Err(ClaimError::EmptyStatement)
        );

        // Oversized statement (> MAX_STATEMENT_BYTES).
        let big_len = MAX_STATEMENT_BYTES + extra_bytes;
        let big_stmt = make_claim_body(claim_id, "server-alice".to_owned(), alice_pk, "sub".to_owned(), vec![b'x'; big_len], 1, [0; 32], 10);
        prop_assert_eq!(
            log.append(&registry, &sign_event(&big_stmt, &alice_key).encode()),
            Err(ClaimError::StatementTooLarge { len: big_len, max: MAX_STATEMENT_BYTES })
        );

        // Unbound key fails with BindingError::UnboundKey.
        let unbound_body = make_claim_body(claim_id, "server-alice".to_owned(), unbound_pk, "sub".to_owned(), vec![1], 1, [0; 32], 10);
        let unbound_err = log.append(&registry, &sign_event(&unbound_body, &unbound_key).encode()).unwrap_err();
        let unbound_is_unbound_key =
            matches!(unbound_err, ClaimError::Binding(BindingError::UnboundKey { .. }));
        prop_assert!(unbound_is_unbound_key);

        // Bad signature under bound key fails with BindingError::BadSignature.
        let good_body = make_claim_body(claim_id, "server-alice".to_owned(), alice_pk, "sub".to_owned(), vec![1], 1, [0; 32], 10);
        let mut bad_signed = sign_event(&good_body, &alice_key);
        bad_signed.signature[flip_byte] ^= flip_mask;
        prop_assert_eq!(
            log.append(&registry, &bad_signed.encode()),
            Err(ClaimError::Binding(BindingError::BadSignature))
        );

        // Reply to unknown target.
        let orphan_reply = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: "server-alice".to_owned(),
            author_key: alice_pk,
            subject: "sub".to_owned(),
            in_reply_to: Some(missing_target),
            statement: vec![2],
            issued_at: 2,
            policy_digest: [0; 32],
            expires_at: 10,
        };
        prop_assert_eq!(
            log.append(&registry, &sign_event(&orphan_reply, &alice_key).encode()),
            Err(ClaimError::UnknownTarget(missing_target))
        );

        // Admit the valid claim, then verify SubjectMismatch on reply.
        prop_assert_eq!(log.append(&registry, &sign_event(&good_body, &alice_key).encode()), Ok(claim_id));
        let wrong_sub_reply = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: "server-alice".to_owned(),
            author_key: alice_pk,
            subject: "other-sub".to_owned(),
            in_reply_to: Some(claim_id),
            statement: vec![3],
            issued_at: 3,
            policy_digest: [0; 32],
            expires_at: 10,
        };
        prop_assert_eq!(
            log.append(&registry, &sign_event(&wrong_sub_reply, &alice_key).encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: "sub".to_owned(),
                reply_subject: "other-sub".to_owned(),
            })
        );
        prop_assert_eq!(log.len(), 1);
    }
}

#[test]
fn max_statement_bytes_exact_boundary_is_admitted() {
    let key = key_from_seed([7u8; 32]);
    let pk = key.verifying_key().to_bytes();
    let mut registry = BindingRegistry::new();
    registry.bind("srv-a", pk).unwrap();

    let body = make_claim_body(
        [1u8; 32],
        "srv-a".to_owned(),
        pk,
        "srv-b".to_owned(),
        vec![b'a'; MAX_STATEMENT_BYTES],
        10,
        [2u8; 32],
        100,
    );
    let mut log = ClaimLog::new();
    assert_eq!(
        log.append(&registry, &sign_event(&body, &key).encode()),
        Ok([1u8; 32])
    );
    assert_eq!(log.len(), 1);
}
