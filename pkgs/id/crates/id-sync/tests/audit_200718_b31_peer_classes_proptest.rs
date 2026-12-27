//! Property-based tests for `id_sync::federation::slices::b31_peer_classes` (#10186).
//!
//! Covers directional peer-class policy matrix invariants, unknown-peer and
//! validity-window defaults, universal gate enforcement across all classes,
//! and explicit relay / non-grantable operation denials.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use proptest::prelude::*;

fn peer_class_strategy() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::Unknown),
    ]
}

fn non_unknown_class_strategy() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
    ]
}

fn operation_strategy() -> impl Strategy<Value = Operation> {
    prop_oneof![
        Just(Operation::AcceptData),
        Just(Operation::SendData),
        Just(Operation::QueryRelay),
        Just(Operation::CompletenessAuthority),
        Just(Operation::CrossTenantAccess),
    ]
}

fn gate_evidence_strategy() -> impl Strategy<Value = GateEvidence> {
    (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(signature_valid, signer_authorized, semantically_valid, scope_authorized)| GateEvidence {
            signature_valid,
            signer_authorized,
            semantically_valid,
            scope_authorized,
        },
    )
}

fn ops_set_strategy() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(operation_strategy(), 0..=5)
}

const fn opposite_direction(direction: Direction) -> Direction {
    match direction {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

fn make_policy(
    class: PeerClass,
    operations: BTreeSet<Operation>,
    relay_granted: bool,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-audit".to_owned(),
        class,
        operations,
        relay_granted,
        scope: "scope-audit".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn wrong_direction_always_takes_precedence(
        has_policy in any::<bool>(),
        class in peer_class_strategy(),
        operations in ops_set_strategy(),
        relay_granted in any::<bool>(),
        operation in operation_strategy(),
        gate in gate_evidence_strategy(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, operations, relay_granted, None, None);
        let policy_ref = has_policy.then_some(&policy);
        let decision = decide(
            policy_ref,
            operation,
            opposite_direction(operation.direction()),
            &gate,
            now,
        );
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn absent_or_unknown_policy_denies_as_unknown_peer(
        operations in ops_set_strategy(),
        relay_granted in any::<bool>(),
        operation in operation_strategy(),
        gate in gate_evidence_strategy(),
        now in any::<u64>(),
    ) {
        let dir = operation.direction();
        prop_assert_eq!(
            decide(None, operation, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        let unknown_policy = make_policy(PeerClass::Unknown, operations, relay_granted, None, None);
        prop_assert_eq!(
            decide(Some(&unknown_policy), operation, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn validity_window_boundaries_enforce_unknown_default(
        class in non_unknown_class_strategy(),
        valid_from in 1u64..10_000,
        span in 1u64..10_000,
        operation in operation_strategy(),
        gate in gate_evidence_strategy(),
    ) {
        let expires_at = valid_from + span;
        let all_ops: BTreeSet<Operation> = [
            Operation::AcceptData,
            Operation::SendData,
            Operation::QueryRelay,
            Operation::CompletenessAuthority,
            Operation::CrossTenantAccess,
        ]
        .into_iter()
        .collect();
        let policy = make_policy(class, all_ops, true, Some(valid_from), Some(expires_at));
        let dir = operation.direction();

        prop_assert!(!policy.in_force_at(valid_from - 1));
        prop_assert!(policy.in_force_at(valid_from));
        prop_assert!(policy.in_force_at(expires_at - 1));
        prop_assert!(!policy.in_force_at(expires_at));

        prop_assert_eq!(
            decide(Some(&policy), operation, dir, &gate, valid_from - 1),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&policy), operation, dir, &gate, expires_at),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn accept_data_never_bypasses_gate_for_any_class(
        class in non_unknown_class_strategy(),
        operations in ops_set_strategy(),
        relay_granted in any::<bool>(),
        gate in gate_evidence_strategy(),
        now in any::<u64>(),
    ) {
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        let policy = make_policy(class, operations.clone(), relay_granted, None, None);
        let decision = decide(
            Some(&policy),
            Operation::AcceptData,
            Direction::Inbound,
            &gate,
            now,
        );
        let expected = match class {
            PeerClass::SendOnly | PeerClass::Unknown => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                if !operations.contains(&Operation::AcceptData) {
                    Decision::Deny(DenyReason::NotConfigured)
                } else if !gate.passed() {
                    Decision::Deny(DenyReason::GateNotPassed)
                } else {
                    Decision::Allow
                }
            }
        };
        prop_assert_eq!(decision, expected);
    }

    #[test]
    fn send_and_relay_and_never_granted_operations_follow_matrix(
        class in non_unknown_class_strategy(),
        operations in ops_set_strategy(),
        relay_granted in any::<bool>(),
        gate in gate_evidence_strategy(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, operations.clone(), relay_granted, None, None);

        let send_decision = decide(
            Some(&policy),
            Operation::SendData,
            Direction::Outbound,
            &gate,
            now,
        );
        let expected_send = match class {
            PeerClass::AcceptSignedFrom | PeerClass::Unknown => {
                Decision::Deny(DenyReason::ClassForbids)
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if operations.contains(&Operation::SendData) {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotConfigured)
                }
            }
        };
        prop_assert_eq!(send_decision, expected_send);

        let relay_decision = decide(
            Some(&policy),
            Operation::QueryRelay,
            Direction::Outbound,
            &gate,
            now,
        );
        let expected_relay = if class == PeerClass::AcceptSignedFrom {
            Decision::Deny(DenyReason::ClassForbids)
        } else if relay_granted {
            Decision::Allow
        } else {
            Decision::Deny(DenyReason::NotGrantedByClass)
        };
        prop_assert_eq!(relay_decision, expected_relay);

        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::CompletenessAuthority,
                Direction::Inbound,
                &GateEvidence::all_pass(),
                now,
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::CrossTenantAccess,
                Direction::Inbound,
                &GateEvidence::all_pass(),
                now,
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
    }
}

#[test]
fn enum_wire_labels_are_distinct_and_non_empty() {
    let classes: BTreeSet<&str> = [
        PeerClass::FullyTrusted,
        PeerClass::SendOnly,
        PeerClass::AcceptSignedFrom,
        PeerClass::Unknown,
    ]
    .into_iter()
    .map(PeerClass::as_str)
    .collect();
    assert_eq!(classes.len(), 4);
    assert!(classes.iter().all(|s| !s.is_empty()));

    let ops: BTreeSet<&str> = [
        Operation::AcceptData,
        Operation::SendData,
        Operation::QueryRelay,
        Operation::CompletenessAuthority,
        Operation::CrossTenantAccess,
    ]
    .into_iter()
    .map(Operation::as_str)
    .collect();
    assert_eq!(ops.len(), 5);
    assert!(ops.iter().all(|s| !s.is_empty()));

    let reasons: BTreeSet<&str> = [
        DenyReason::UnknownPeer,
        DenyReason::NotConfigured,
        DenyReason::ClassForbids,
        DenyReason::GateNotPassed,
        DenyReason::NotGrantedByClass,
        DenyReason::WrongDirection,
    ]
    .into_iter()
    .map(DenyReason::as_str)
    .collect();
    assert_eq!(reasons.len(), 6);
    assert!(reasons.iter().all(|s| !s.is_empty()));
}
