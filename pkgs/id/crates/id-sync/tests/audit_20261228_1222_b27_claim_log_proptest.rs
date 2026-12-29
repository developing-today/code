//! Property-based audit suite for `id_sync::federation::slices::b27_claim_log`
//! (`Refs #4406`, `Refs #25105`).
//!
//! Covers:
//! - Canonical `EventBody::canonical_bytes()` (`CLAIM_DOMAIN` prefix) and
//!   `SignedEvent::encode()` / `decode()` round-trips for both `EventKind::Claim`
//!   and `EventKind::Reply`, plus fail-closed rejection of truncated,
//!   domain-corrupted, or trailing-garbage bytes and panic-free arbitrary decode.
//! - `ClaimLog::append()` fail-closed error paths (`EmptyAuthor`, `EmptySubject`,
//!   `EmptyStatement`, `StatementTooLarge`, `UnknownTarget`, `SubjectMismatch`,
//!   `DuplicateId`, and unbound-key `Binding`).
//! - Multi-author claim and reply log accounting (`get`, `contains`, `len`,
//!   `count_for_subject`, `replies_to`, `evidence`, and `summary`).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent,
    sign_event,
};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,10}"
}

fn make_body(
    event_id: [u8; 32],
    kind: EventKind,
    author: &str,
    sk: &SigningKey,
    subject: &str,
    in_reply_to: Option<[u8; 32]>,
    statement: Vec<u8>,
    issued_at: u64,
    policy_digest: [u8; 32],
    expires_at: u64,
) -> EventBody {
    EventBody {
        event_id,
        kind,
        author: author.to_owned(),
        author_key: sk.verifying_key().to_bytes(),
        subject: subject.to_owned(),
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
    fn signed_event_encode_decode_roundtrip_and_corruption(
        seed in prop::array::uniform32(any::<u8>()),
        event_id in prop::array::uniform32(any::<u8>()),
        target_id in prop::array::uniform32(any::<u8>()),
        policy_digest in prop::array::uniform32(any::<u8>()),
        author in arb_ident(),
        subject in arb_ident(),
        statement in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in 0_u64..100_000_u64,
        ttl in 1_u64..10_000_u64,
        is_reply in any::<bool>(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let (kind, reply_to) = if is_reply {
            (EventKind::Reply, Some(target_id))
        } else {
            (EventKind::Claim, None)
        };
        prop_assert!(!kind.as_str().is_empty());

        let body = make_body(
            event_id,
            kind,
            &author,
            &sk,
            &subject,
            reply_to,
            statement,
            issued_at,
            policy_digest,
            issued_at.saturating_add(ttl),
        );
        prop_assert!(body.canonical_bytes().starts_with(CLAIM_DOMAIN));

        let signed = sign_event(&body, &sk);
        let wire = signed.encode();
        prop_assert_eq!(SignedEvent::decode(&wire), Ok(signed));

        // Truncated wire fails closed.
        prop_assert!(SignedEvent::decode(&wire[..wire.len() - 1]).is_err());

        // Trailing garbage fails closed.
        let mut trailed = wire.clone();
        trailed.push(0x42);
        prop_assert!(SignedEvent::decode(&trailed).is_err());

        // Corrupted domain prefix fails closed.
        let mut bad_dom = wire;
        bad_dom[0] ^= 0xFF;
        prop_assert!(SignedEvent::decode(&bad_dom).is_err());
    }

    #[test]
    fn signed_event_decode_is_panic_free_on_arbitrary_bytes(
        bytes in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let _ = SignedEvent::decode(&bytes);
    }

    #[test]
    fn claim_log_rejects_empty_oversize_unbound_and_mismatched_events(
        seed_a in prop::array::uniform32(any::<u8>()),
        seed_unbound in prop::array::uniform32(any::<u8>()),
        ev_claim in prop::array::uniform32(any::<u8>()),
        ev_reply in prop::array::uniform32(any::<u8>()),
        ev_other in prop::array::uniform32(any::<u8>()),
        policy_digest in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assume!(seed_a != seed_unbound);
        prop_assume!(ev_claim != ev_reply && ev_claim != ev_other && ev_reply != ev_other);

        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_u = SigningKey::from_bytes(&seed_unbound);

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("alice", sk_a.verifying_key().to_bytes()).is_ok());

        let mut log = ClaimLog::new();
        prop_assert!(log.is_empty());

        // EmptyAuthor
        let b = make_body(ev_other, EventKind::Claim, "", &sk_a, "bob", None, b"x".to_vec(), 10, policy_digest, 20);
        prop_assert_eq!(log.append(&registry, &sign_event(&b, &sk_a).encode()), Err(ClaimError::EmptyAuthor));

        // EmptySubject
        let b = make_body(ev_other, EventKind::Claim, "alice", &sk_a, "", None, b"x".to_vec(), 10, policy_digest, 20);
        prop_assert_eq!(log.append(&registry, &sign_event(&b, &sk_a).encode()), Err(ClaimError::EmptySubject));

        // EmptyStatement
        let b = make_body(ev_other, EventKind::Claim, "alice", &sk_a, "bob", None, Vec::new(), 10, policy_digest, 20);
        prop_assert_eq!(log.append(&registry, &sign_event(&b, &sk_a).encode()), Err(ClaimError::EmptyStatement));

        // StatementTooLarge
        let big = vec![b'a'; MAX_STATEMENT_BYTES + 1];
        let b = make_body(ev_other, EventKind::Claim, "alice", &sk_a, "bob", None, big, 10, policy_digest, 20);
        prop_assert_eq!(
            log.append(&registry, &sign_event(&b, &sk_a).encode()),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + 1,
                max: MAX_STATEMENT_BYTES,
            })
        );

        // Unbound signer fails with ClaimError::Binding(_)
        let b = make_body(ev_other, EventKind::Claim, "mallory", &sk_u, "bob", None, b"x".to_vec(), 10, policy_digest, 20);
        prop_assert!(matches!(
            log.append(&registry, &sign_event(&b, &sk_u).encode()),
            Err(ClaimError::Binding(_))
        ));

        // Reply to unknown target fails with UnknownTarget
        let b = make_body(ev_reply, EventKind::Reply, "alice", &sk_a, "bob", Some(ev_claim), b"ans".to_vec(), 11, policy_digest, 21);
        prop_assert_eq!(
            log.append(&registry, &sign_event(&b, &sk_a).encode()),
            Err(ClaimError::UnknownTarget(ev_claim))
        );

        // Append valid claim, then verify DuplicateId and SubjectMismatch
        let claim_body = make_body(ev_claim, EventKind::Claim, "alice", &sk_a, "bob", None, b"claim".to_vec(), 10, policy_digest, 20);
        let claim_wire = sign_event(&claim_body, &sk_a).encode();
        prop_assert_eq!(log.append(&registry, &claim_wire), Ok(ev_claim));
        prop_assert_eq!(log.append(&registry, &claim_wire), Err(ClaimError::DuplicateId(ev_claim)));

        let bad_subj = make_body(ev_reply, EventKind::Reply, "alice", &sk_a, "charlie", Some(ev_claim), b"ans".to_vec(), 11, policy_digest, 21);
        prop_assert_eq!(
            log.append(&registry, &sign_event(&bad_subj, &sk_a).encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: "bob".to_owned(),
                reply_subject: "charlie".to_owned(),
            })
        );
    }

    #[test]
    fn claim_log_append_replies_evidence_and_summary_accounting(
        seed_a in prop::array::uniform32(any::<u8>()),
        seed_b in prop::array::uniform32(any::<u8>()),
        ev_c1 in prop::array::uniform32(any::<u8>()),
        ev_r1 in prop::array::uniform32(any::<u8>()),
        ev_c2 in prop::array::uniform32(any::<u8>()),
        policy_digest in prop::array::uniform32(any::<u8>()),
        stmt1 in prop::collection::vec(any::<u8>(), 1..64),
        stmt2 in prop::collection::vec(any::<u8>(), 1..64),
        stmt3 in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(seed_a != seed_b);
        prop_assume!(ev_c1 != ev_r1 && ev_c1 != ev_c2 && ev_r1 != ev_c2);

        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_b = SigningKey::from_bytes(&seed_b);

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("alice", sk_a.verifying_key().to_bytes()).is_ok());
        prop_assert!(registry.bind("bob", sk_b.verifying_key().to_bytes()).is_ok());

        let mut log = ClaimLog::new();
        let c1 = make_body(ev_c1, EventKind::Claim, "alice", &sk_a, "subj-1", None, stmt1, 100, policy_digest, 200);
        let r1 = make_body(ev_r1, EventKind::Reply, "bob", &sk_b, "subj-1", Some(ev_c1), stmt2, 101, policy_digest, 201);
        let c2 = make_body(ev_c2, EventKind::Claim, "bob", &sk_b, "subj-2", None, stmt3, 102, policy_digest, 202);

        prop_assert_eq!(log.append(&registry, &sign_event(&c1, &sk_a).encode()), Ok(ev_c1));
        prop_assert_eq!(log.append(&registry, &sign_event(&r1, &sk_b).encode()), Ok(ev_r1));
        prop_assert_eq!(log.append(&registry, &sign_event(&c2, &sk_b).encode()), Ok(ev_c2));

        prop_assert_eq!(log.len(), 3);
        prop_assert!(!log.is_empty());
        prop_assert!(log.contains(&ev_c1));
        prop_assert!(log.contains(&ev_r1));
        prop_assert!(log.get(&ev_c2).is_some());
        prop_assert_eq!(log.count_for_subject("subj-1"), 2);
        prop_assert_eq!(log.count_for_subject("subj-2"), 1);
        prop_assert_eq!(log.replies_to(&ev_c1).len(), 1);
        prop_assert_eq!(log.evidence().count(), 3);

        let summary = log.summary();
        prop_assert_eq!(summary.total_events, 3);
        prop_assert_eq!(summary.claims, 2);
        prop_assert_eq!(summary.replies, 1);
        prop_assert_eq!(summary.distinct_authors, 2);
        prop_assert_eq!(summary.distinct_subjects, 2);
    }
}
