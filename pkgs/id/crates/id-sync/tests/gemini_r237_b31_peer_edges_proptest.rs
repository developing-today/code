//! Complementary boundary and edge-case property-based tests for
//! `id_sync::federation::slices::b31_peer_classes` (Run 237, Refs #10186).

use std::collections::BTreeSet;

use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use proptest::prelude::*;

fn arb_operation() -> impl Strategy<Value = Operation> {
    prop_oneof![
        Just(Operation::AcceptData),
        Just(Operation::SendData),
        Just(Operation::QueryRelay),
        Just(Operation::CompletenessAuthority),
        Just(Operation::CrossTenantAccess),
    ]
}

fn arb_active_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
    ]
}

proptest! {
    #[test]
    fn validity_window_is_half_open_valid_from_inclusive_expires_at_exclusive(
        class in arb_active_class(),
        valid_from in 1u64..=100_000,
        span in 1u64..=10_000,
    ) {
        let expires_at = valid_from + span;
        let ops: BTreeSet<Operation> = [Operation::AcceptData, Operation::SendData]
            .into_iter()
            .collect();
        let policy = PeerPolicy {
            peer_id: String::from("peer-boundary"),
            class,
            operations: ops,
            relay_granted: true,
            scope: String::from("scope-boundary"),
            policy_version: 2,
            valid_from: Some(valid_from),
            expires_at: Some(expires_at),
        };

        prop_assert!(!policy.in_force_at(valid_from - 1));
        prop_assert!(policy.in_force_at(valid_from));
        prop_assert!(policy.in_force_at(expires_at - 1));
        prop_assert!(!policy.in_force_at(expires_at));

        // Exact boundary checks through `decide`.
        let gate = GateEvidence::all_pass();
        prop_assert_eq!(
            decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, valid_from - 1),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, expires_at),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn inverted_validity_window_never_activates(
        class in arb_active_class(),
        expires_at in 0u64..=100_000,
        gap in 0u64..=1000,
        probe in 0u64..=102_000,
        op in arb_operation(),
    ) {
        let valid_from = expires_at + gap;
        let policy = PeerPolicy {
            peer_id: String::from("peer-inverted"),
            class,
            operations: [Operation::AcceptData, Operation::SendData].into_iter().collect(),
            relay_granted: true,
            scope: String::from("scope-inv"),
            policy_version: 3,
            valid_from: Some(valid_from),
            expires_at: Some(expires_at),
        };
        prop_assert!(!policy.in_force_at(probe));
        prop_assert_eq!(
            decide(Some(&policy), op, op.direction(), &GateEvidence::all_pass(), probe),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn policy_version_changes_never_alter_single_snapshot_verdict(
        class in arb_active_class(),
        ver_a in any::<u64>(),
        ver_b in any::<u64>(),
        relay_granted in any::<bool>(),
        op in arb_operation(),
        now in any::<u64>(),
    ) {
        let ops: BTreeSet<Operation> = [Operation::AcceptData, Operation::SendData]
            .into_iter()
            .collect();
        let policy_a = PeerPolicy {
            peer_id: String::from("peer-ver"),
            class,
            operations: ops.clone(),
            relay_granted,
            scope: String::from("scope-ver"),
            policy_version: ver_a,
            valid_from: None,
            expires_at: None,
        };
        let policy_b = PeerPolicy {
            policy_version: ver_b,
            ..policy_a.clone()
        };
        let gate = GateEvidence::all_pass();
        prop_assert_eq!(
            decide(Some(&policy_a), op, op.direction(), &gate, now),
            decide(Some(&policy_b), op, op.direction(), &gate, now)
        );
    }
}
