//! Property-based audit suite for `id_sync::federation::slices::b27_claim_log`
//! (#4406, #25105).
//!
//! Covers canonical `SignedEvent` encode/decode round-trips, wire error paths
//! (`UnknownKind`, truncation, trailing bytes, bad domain), equal statement
//! size boundaries for claims and replies (`MAX_STATEMENT_BYTES`), B05 signer
//! binding enforcement, reply-chain/subject-matching invariants, duplicate-id
//! rejection, `ClaimLogSummary` accounting, and S1.98 reputation-neutral
//! `Evidence` invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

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

fn arb_nonempty_ident() -> impl Strategy<Value = String> {
    "[a-z0-9._-]{1,24}"
}

fn arb_statement() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=128)
}

proptest! {
    #[test]
    fn signed_event_wire_round_trip_and_malformed_rejection(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        is_reply in any::<bool>(),
        reply_target in any::<[u8; 32]>(),
        author in arb_nonempty_ident(),
        subject in arb_nonempty_ident(),
        statement in arb_statement(),
        issued_at in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        expires_at in any::<u64>(),
        extra_byte in any::<u8>(),
        bad_kind in (3_u8..=u8::MAX),
    ) {
        let signing = make_key(seed);
        let body = EventBody {
            event_id,
            kind: if is_reply { EventKind::Reply } else { EventKind::Claim },
            author,
            author_key: signing.verifying_key().to_bytes(),
            subject,
            in_reply_to: if is_reply { Some(reply_target) } else { None },
            statement,
            issued_at,
            policy_digest,
            expires_at,
        };
        let signed = sign_event(&body, &signing);
        let wire = signed.encode();

        let decoded = SignedEvent::decode(&wire).unwrap();
        prop_assert_eq!(decoded, signed);

        // Trailing byte must be rejected as Malformed.
        let mut with_trailing = wire.clone();
        with_trailing.push(extra_byte);
        prop_assert_eq!(SignedEvent::decode(&with_trailing), Err(ClaimError::Malformed));

        // Truncating final byte must be rejected as Malformed.
        let mut truncated = wire.clone();
        truncated.pop();
        prop_assert_eq!(SignedEvent::decode(&truncated), Err(ClaimError::Malformed));

        // Corrupting the domain prefix must be rejected as Malformed.
        let mut bad_domain = wire.clone();
        bad_domain[0] ^= 0xFF;
        prop_assert_eq!(SignedEvent::decode(&bad_domain), Err(ClaimError::Malformed));

        // Replacing the kind tag byte (immediately after CLAIM_DOMAIN + 32-byte event_id)
        // with an unknown tag must return UnknownKind(bad_kind).
        let kind_offset = CLAIM_DOMAIN.len() + 32;
        let mut bad_tag_wire = wire;
        bad_tag_wire[kind_offset] = bad_kind;
        prop_assert_eq!(
            SignedEvent::decode(&bad_tag_wire),
            Err(ClaimError::UnknownKind(bad_kind))
        );
    }

    #[test]
    fn claim_log_enforces_claim_reply_correction_chain_and_summary_invariants(
        alice_seed in any::<[u8; 32]>(),
        bob_seed in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        correction_id in any::<[u8; 32]>(),
        subject in arb_nonempty_ident(),
        other_subject in arb_nonempty_ident(),
        claim_stmt in arb_statement(),
        reply_stmt in arb_statement(),
        corr_stmt in arb_statement(),
        issued_at in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        expires_at in any::<u64>(),
    ) {
        prop_assume!(alice_seed != bob_seed);
        prop_assume!(claim_id != reply_id && reply_id != correction_id && claim_id != correction_id);

        let alice = make_key(alice_seed);
        let bob = make_key(bob_seed);
        let mut registry = BindingRegistry::new();
        registry.bind("alice", alice.verifying_key().to_bytes()).unwrap();
        registry.bind("bob", bob.verifying_key().to_bytes()).unwrap();

        let mut log = ClaimLog::new();
        prop_assert!(log.is_empty());

        // 1. Append claim by alice about `subject`.
        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: "alice".to_owned(),
            author_key: alice.verifying_key().to_bytes(),
            subject: subject.clone(),
            in_reply_to: None,
            statement: claim_stmt,
            issued_at,
            policy_digest,
            expires_at,
        };
        let claim_wire = sign_event(&claim_body, &alice).encode();
        prop_assert_eq!(log.append(&registry, &claim_wire), Ok(claim_id));

        // Duplicate event id is refused and does not mutate log length.
        prop_assert_eq!(log.append(&registry, &claim_wire), Err(ClaimError::DuplicateId(claim_id)));
        prop_assert_eq!(log.len(), 1);

        // 2. Reply naming a different subject is refused with SubjectMismatch.
        if other_subject != subject {
            let bad_reply_body = EventBody {
                event_id: reply_id,
                kind: EventKind::Reply,
                author: "bob".to_owned(),
                author_key: bob.verifying_key().to_bytes(),
                subject: other_subject.clone(),
                in_reply_to: Some(claim_id),
                statement: reply_stmt.clone(),
                issued_at,
                policy_digest,
                expires_at,
            };
            let bad_wire = sign_event(&bad_reply_body, &bob).encode();
            prop_assert_eq!(
                log.append(&registry, &bad_wire),
                Err(ClaimError::SubjectMismatch {
                    target_subject: subject.clone(),
                    reply_subject: other_subject,
                })
            );
            prop_assert_eq!(log.len(), 1);
        }

        // 3. Valid reply by bob naming the same subject is admitted.
        let reply_body = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: "bob".to_owned(),
            author_key: bob.verifying_key().to_bytes(),
            subject: subject.clone(),
            in_reply_to: Some(claim_id),
            statement: reply_stmt,
            issued_at,
            policy_digest,
            expires_at,
        };
        let reply_wire = sign_event(&reply_body, &bob).encode();
        prop_assert_eq!(log.append(&registry, &reply_wire), Ok(reply_id));

        // 4. Correction reply by alice targeting bob's reply is admitted.
        let corr_body = EventBody {
            event_id: correction_id,
            kind: EventKind::Reply,
            author: "alice".to_owned(),
            author_key: alice.verifying_key().to_bytes(),
            subject: subject.clone(),
            in_reply_to: Some(reply_id),
            statement: corr_stmt,
            issued_at,
            policy_digest,
            expires_at,
        };
        let corr_wire = sign_event(&corr_body, &alice).encode();
        prop_assert_eq!(log.append(&registry, &corr_wire), Ok(correction_id));

        // Ordering, lookup, replies_to, and summary invariants.
        prop_assert_eq!(log.len(), 3);
        prop_assert!(log.contains(&claim_id));
        prop_assert!(log.contains(&reply_id));
        prop_assert!(log.contains(&correction_id));
        prop_assert_eq!(log.count_for_subject(&subject), 3);
        prop_assert_eq!(log.replies_to(&claim_id).len(), 1);
        prop_assert_eq!(log.replies_to(&claim_id)[0].body.event_id, reply_id);
        prop_assert_eq!(log.replies_to(&reply_id).len(), 1);
        prop_assert_eq!(log.replies_to(&reply_id)[0].body.event_id, correction_id);

        let ordered_ids: Vec<[u8; 32]> = log.iter().map(|e| e.body.event_id).collect();
        prop_assert_eq!(ordered_ids, vec![claim_id, reply_id, correction_id]);

        let summary = log.summary();
        prop_assert_eq!(summary.total_events, 3);
        prop_assert_eq!(summary.claims, 1);
        prop_assert_eq!(summary.replies, 2);
        prop_assert_eq!(summary.distinct_authors, 2);
        prop_assert_eq!(summary.distinct_subjects, 1);

        // S1.98: every emitted Evidence record is strictly reputation-neutral.
        let evidence: Vec<_> = log.evidence().collect();
        prop_assert_eq!(evidence.len(), 3);
        for ev in &evidence {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    #[test]
    fn claim_log_rejects_oversized_empty_and_unbound_entries(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        unknown_target in any::<[u8; 32]>(),
        extra_bytes in 1_usize..=256_usize,
    ) {
        let key = make_key(seed);
        let mut registry = BindingRegistry::new();
        registry.bind("alice", key.verifying_key().to_bytes()).unwrap();
        let mut log = ClaimLog::new();

        // Empty author
        let empty_author = EventBody {
            event_id,
            kind: EventKind::Claim,
            author: String::new(),
            author_key: key.verifying_key().to_bytes(),
            subject: "peer-y".to_owned(),
            in_reply_to: None,
            statement: b"hello".to_vec(),
            issued_at: 1,
            policy_digest: [0_u8; 32],
            expires_at: 10,
        };
        prop_assert_eq!(
            log.append(&registry, &sign_event(&empty_author, &key).encode()),
            Err(ClaimError::EmptyAuthor)
        );

        // Empty subject
        let empty_subject = EventBody {
            author: "alice".to_owned(),
            subject: String::new(),
            ..empty_author.clone()
        };
        prop_assert_eq!(
            log.append(&registry, &sign_event(&empty_subject, &key).encode()),
            Err(ClaimError::EmptySubject)
        );

        // Empty statement
        let empty_stmt = EventBody {
            author: "alice".to_owned(),
            subject: "peer-y".to_owned(),
            statement: Vec::new(),
            ..empty_author.clone()
        };
        prop_assert_eq!(
            log.append(&registry, &sign_event(&empty_stmt, &key).encode()),
            Err(ClaimError::EmptyStatement)
        );

        // Statement strictly over MAX_STATEMENT_BYTES
        let too_large_len = MAX_STATEMENT_BYTES + extra_bytes;
        let oversized = EventBody {
            author: "alice".to_owned(),
            subject: "peer-y".to_owned(),
            statement: vec![b'x'; too_large_len],
            ..empty_author.clone()
        };
        prop_assert_eq!(
            log.append(&registry, &sign_event(&oversized, &key).encode()),
            Err(ClaimError::StatementTooLarge {
                len: too_large_len,
                max: MAX_STATEMENT_BYTES,
            })
        );

        // Reply targeting unknown event id
        let orphan_reply = EventBody {
            event_id,
            kind: EventKind::Reply,
            author: "alice".to_owned(),
            author_key: key.verifying_key().to_bytes(),
            subject: "peer-y".to_owned(),
            in_reply_to: Some(unknown_target),
            statement: b"orphan".to_vec(),
            issued_at: 1,
            policy_digest: [0_u8; 32],
            expires_at: 10,
        };
        prop_assert_eq!(
            log.append(&registry, &sign_event(&orphan_reply, &key).encode()),
            Err(ClaimError::UnknownTarget(unknown_target))
        );

        // Unbound identity
        let empty_registry = BindingRegistry::new();
        let valid_claim = EventBody {
            author: "alice".to_owned(),
            subject: "peer-y".to_owned(),
            statement: b"valid".to_vec(),
            ..empty_author
        };
        prop_assert!(matches!(
            log.append(&empty_registry, &sign_event(&valid_claim, &key).encode()),
            Err(ClaimError::Binding(_))
        ));

        prop_assert!(log.is_empty());
    }
}

#[test]
fn b27_equal_max_statement_boundary_and_event_kind_invariants() {
    assert_eq!(CLAIM_DOMAIN, b"id-sync/b27-claim/v1");
    assert_eq!(MAX_STATEMENT_BYTES, 1024);

    let labels: BTreeSet<&str> = EventKind::ALL.iter().map(|k| k.as_str()).collect();
    assert_eq!(labels.len(), EventKind::ALL.len());
    assert_eq!(EventKind::Claim.as_str(), "claim");
    assert_eq!(EventKind::Reply.as_str(), "reply");

    // Equal MAX_STATEMENT_BYTES boundary for both Claim and Reply (S1.95).
    let alice = make_key([1_u8; 32]);
    let bob = make_key([2_u8; 32]);
    let mut registry = BindingRegistry::new();
    registry
        .bind("alice", alice.verifying_key().to_bytes())
        .unwrap();
    registry
        .bind("bob", bob.verifying_key().to_bytes())
        .unwrap();

    let mut log = ClaimLog::new();
    let claim_id = [10_u8; 32];
    let reply_id = [20_u8; 32];

    let max_claim = EventBody {
        event_id: claim_id,
        kind: EventKind::Claim,
        author: "alice".to_owned(),
        author_key: alice.verifying_key().to_bytes(),
        subject: "bob".to_owned(),
        in_reply_to: None,
        statement: vec![b'a'; MAX_STATEMENT_BYTES],
        issued_at: 0,
        policy_digest: [0xAA_u8; 32],
        expires_at: u64::MAX,
    };
    assert_eq!(
        log.append(&registry, &sign_event(&max_claim, &alice).encode()),
        Ok(claim_id)
    );

    let max_reply = EventBody {
        event_id: reply_id,
        kind: EventKind::Reply,
        author: "bob".to_owned(),
        author_key: bob.verifying_key().to_bytes(),
        subject: "bob".to_owned(),
        in_reply_to: Some(claim_id),
        statement: vec![b'b'; MAX_STATEMENT_BYTES],
        issued_at: u64::MAX,
        policy_digest: [0xBB_u8; 32],
        expires_at: u64::MAX,
    };
    assert_eq!(
        log.append(&registry, &sign_event(&max_reply, &bob).encode()),
        Ok(reply_id)
    );
    assert_eq!(log.len(), 2);
}
