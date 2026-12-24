//! Run 49 cross-module property-based tests for `federation::slices::b31_peer_classes`
//! and `federation::slices::b27_claim_log` (`Refs #4406`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::{
    ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent, sign_event,
};
use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use proptest::prelude::*;

fn arb_peer_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::Unknown),
    ]
}

fn arb_operation() -> impl Strategy<Value = Operation> {
    prop_oneof![
        Just(Operation::AcceptData),
        Just(Operation::SendData),
        Just(Operation::QueryRelay),
        Just(Operation::CompletenessAuthority),
        Just(Operation::CrossTenantAccess),
    ]
}

fn arb_gate() -> impl Strategy<Value = GateEvidence> {
    (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(signature_valid, signer_authorized, semantically_valid, scope_authorized)| GateEvidence {
            signature_valid,
            signer_authorized,
            semantically_valid,
            scope_authorized,
        },
    )
}

fn all_ops() -> BTreeSet<Operation> {
    [
        Operation::AcceptData,
        Operation::SendData,
        Operation::QueryRelay,
        Operation::CompletenessAuthority,
        Operation::CrossTenantAccess,
    ]
    .into_iter()
    .collect()
}

fn policy_with(
    class: PeerClass,
    operations: BTreeSet<Operation>,
    relay_granted: bool,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-r49".to_owned(),
        class,
        operations,
        relay_granted,
        scope: "scope-r49".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #[test]
    fn b31_wrong_direction_always_denies_wrong_direction(
        class in arb_peer_class(),
        op in arb_operation(),
        gate in arb_gate(),
        relay_granted in any::<bool>(),
        now in any::<u64>(),
    ) {
        let wrong_dir = match op.direction() {
            Direction::Inbound => Direction::Outbound,
            Direction::Outbound => Direction::Inbound,
        };
        let policy = policy_with(class, all_ops(), relay_granted, None, None);
        prop_assert_eq!(
            decide(Some(&policy), op, wrong_dir, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );
        prop_assert_eq!(
            decide(None, op, wrong_dir, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );
    }

    #[test]
    fn b31_unknown_or_out_of_window_policy_denies_unknown_peer(
        op in arb_operation(),
        gate in arb_gate(),
        from in 10u64..10_000u64,
        span in 1u64..10_000u64,
    ) {
        let dir = op.direction();
        let until = from + span;
        let policy = policy_with(
            PeerClass::FullyTrusted,
            all_ops(),
            true,
            Some(from),
            Some(until),
        );
        prop_assert_eq!(
            decide(None, op, dir, &gate, from),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&policy), op, dir, &gate, from - 1),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&policy), op, dir, &gate, until),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        let unknown = policy_with(PeerClass::Unknown, all_ops(), true, None, None);
        prop_assert_eq!(
            decide(Some(&unknown), op, dir, &gate, from),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn b31_never_granted_by_class_operations_always_denied(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        op in prop_oneof![
            Just(Operation::CompletenessAuthority),
            Just(Operation::CrossTenantAccess),
        ],
        now in any::<u64>(),
    ) {
        let policy = policy_with(class, all_ops(), true, None, None);
        prop_assert_eq!(
            decide(Some(&policy), op, op.direction(), &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
    }

    #[test]
    fn b31_inbound_accept_requires_full_gate_for_all_accepting_classes(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::AcceptSignedFrom),
        ],
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let policy = policy_with(class, all_ops(), false, None, None);
        let decision = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
        if gate.passed() {
            prop_assert_eq!(decision, Decision::Allow);
        } else {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::GateNotPassed));
        }
    }

    #[test]
    fn b27_signed_event_wire_roundtrip_and_trailing_byte_rejection(
        event_id in any::<[u8; 32]>(),
        seed in any::<[u8; 32]>(),
        is_reply in any::<bool>(),
        target_id in any::<[u8; 32]>(),
        author in "[a-z0-9_-]{1,24}",
        subject in "[a-z0-9_-]{1,24}",
        statement in proptest::collection::vec(any::<u8>(), 1..128),
        issued_at in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        expires_at in any::<u64>(),
        extra_byte in any::<u8>(),
    ) {
        let signing = SigningKey::from_bytes(&seed);
        let body = EventBody {
            event_id,
            kind: if is_reply { EventKind::Reply } else { EventKind::Claim },
            author,
            author_key: signing.verifying_key().to_bytes(),
            subject,
            in_reply_to: if is_reply { Some(target_id) } else { None },
            statement,
            issued_at,
            policy_digest,
            expires_at,
        };
        let signed = sign_event(&body, &signing);
        let wire = signed.encode();
        let decoded = SignedEvent::decode(&wire)?;
        prop_assert_eq!(decoded, signed);

        let mut with_trailing = wire;
        with_trailing.push(extra_byte);
        prop_assert_eq!(SignedEvent::decode(&with_trailing), Err(ClaimError::Malformed));
    }

    #[test]
    fn b27_claim_and_reply_append_enforces_binding_dedup_and_zero_reputation_delta(
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        author_seed in any::<[u8; 32]>(),
        subject_seed in any::<[u8; 32]>(),
        claim_stmt in proptest::collection::vec(any::<u8>(), 1..64),
        reply_stmt in proptest::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(claim_id != reply_id);
        prop_assume!(author_seed != subject_seed);

        let author_key = SigningKey::from_bytes(&author_seed);
        let subject_key = SigningKey::from_bytes(&subject_seed);
        let mut registry = BindingRegistry::new();
        registry
            .bind("server-x", author_key.verifying_key().to_bytes())
            .unwrap();
        registry
            .bind("server-y", subject_key.verifying_key().to_bytes())
            .unwrap();

        let claim = sign_event(
            &EventBody {
                event_id: claim_id,
                kind: EventKind::Claim,
                author: "server-x".to_owned(),
                author_key: author_key.verifying_key().to_bytes(),
                subject: "server-y".to_owned(),
                in_reply_to: None,
                statement: claim_stmt,
                issued_at: 100,
                policy_digest: [1u8; 32],
                expires_at: 500,
            },
            &author_key,
        );
        let reply = sign_event(
            &EventBody {
                event_id: reply_id,
                kind: EventKind::Reply,
                author: "server-y".to_owned(),
                author_key: subject_key.verifying_key().to_bytes(),
                subject: "server-y".to_owned(),
                in_reply_to: Some(claim_id),
                statement: reply_stmt,
                issued_at: 101,
                policy_digest: [2u8; 32],
                expires_at: 500,
            },
            &subject_key,
        );

        let mut log = ClaimLog::new();
        prop_assert_eq!(log.append(&registry, &claim.encode()), Ok(claim_id));
        prop_assert_eq!(
            log.append(&registry, &claim.encode()),
            Err(ClaimError::DuplicateId(claim_id))
        );
        prop_assert_eq!(log.append(&registry, &reply.encode()), Ok(reply_id));
        prop_assert_eq!(log.len(), 2);

        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    #[test]
    fn b27_oversized_statements_rejected_equally_for_claims_and_replies(
        overflow in 1usize..128usize,
        seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut registry = BindingRegistry::new();
        registry.bind("author-a", key.verifying_key().to_bytes()).unwrap();

        let big_stmt = vec![b'x'; MAX_STATEMENT_BYTES + overflow];
        let claim = sign_event(
            &EventBody {
                event_id: [1u8; 32],
                kind: EventKind::Claim,
                author: "author-a".to_owned(),
                author_key: key.verifying_key().to_bytes(),
                subject: "subject-b".to_owned(),
                in_reply_to: None,
                statement: big_stmt.clone(),
                issued_at: 10,
                policy_digest: [0u8; 32],
                expires_at: 20,
            },
            &key,
        );
        let reply = sign_event(
            &EventBody {
                event_id: [2u8; 32],
                kind: EventKind::Reply,
                author: "author-a".to_owned(),
                author_key: key.verifying_key().to_bytes(),
                subject: "subject-b".to_owned(),
                in_reply_to: Some([1u8; 32]),
                statement: big_stmt,
                issued_at: 11,
                policy_digest: [0u8; 32],
                expires_at: 20,
            },
            &key,
        );

        let mut log = ClaimLog::new();
        let expected = Err(ClaimError::StatementTooLarge {
            len: MAX_STATEMENT_BYTES + overflow,
            max: MAX_STATEMENT_BYTES,
        });
        prop_assert_eq!(log.append(&registry, &claim.encode()), expected.clone());
        prop_assert_eq!(log.append(&registry, &reply.encode()), expected);
        prop_assert!(log.is_empty());
    }
}
