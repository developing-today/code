//! Property-based integration tests for [`id_sync::federation::slices::b31_peer_classes`]
//! (slice B31, #10186).
//!
//! Run 178 audit (`seed b204bcab66ad3810`, `base_sha d28764a486d594ea0bdd60e678935341f1f8c4a3`).
//! Verifies the directional peer-class policy matrix: gate evidence accounting,
//! direction-check precedence, half-open validity windows, unknown-peer default,
//! universal non-waivable inbound gate, outbound send invariance to gate evidence,
//! explicit relay grant precedence, and never-granted authority operations.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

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

fn arb_active_peer_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
    ]
}

fn arb_direction() -> impl Strategy<Value = Direction> {
    prop_oneof![Just(Direction::Inbound), Just(Direction::Outbound)]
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

fn arb_operations_set() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(arb_operation(), 0..=5)
}

fn arb_gate_evidence() -> impl Strategy<Value = GateEvidence> {
    (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(signature_valid, signer_authorized, semantically_valid, scope_authorized)| GateEvidence {
            signature_valid,
            signer_authorized,
            semantically_valid,
            scope_authorized,
        },
    )
}

fn make_policy(
    class: PeerClass,
    operations: BTreeSet<Operation>,
    relay_granted: bool,
    policy_version: u64,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-audit-145314".to_owned(),
        class,
        operations,
        relay_granted,
        scope: "scope-audit".to_owned(),
        policy_version,
        valid_from,
        expires_at,
    }
}

fn opposite_direction(dir: Direction) -> Direction {
    match dir {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn prop_gate_evidence_passed_and_failed_count_partition(gate in arb_gate_evidence()) {
        let expected_failed = usize::from(!gate.signature_valid)
            + usize::from(!gate.signer_authorized)
            + usize::from(!gate.semantically_valid)
            + usize::from(!gate.scope_authorized);

        prop_assert_eq!(gate.failed_count(), expected_failed);
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), expected_failed == 0);
        prop_assert_eq!(gate.passed(), gate == GateEvidence::all_pass());
    }

    #[test]
    fn prop_wrong_direction_precedes_all_other_checks(
        has_policy in any::<bool>(),
        class in arb_peer_class(),
        operations in arb_operations_set(),
        relay_granted in any::<bool>(),
        valid_from in proptest::option::of(any::<u64>()),
        expires_at in proptest::option::of(any::<u64>()),
        operation in arb_operation(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, operations, relay_granted, 1, valid_from, expires_at);
        let policy_ref = if has_policy { Some(&policy) } else { None };
        let wrong_dir = opposite_direction(operation.direction());

        let decision = decide(policy_ref, operation, wrong_dir, &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn prop_validity_window_half_open_and_unknown_peer_default(
        class in arb_peer_class(),
        operations in arb_operations_set(),
        relay_granted in any::<bool>(),
        valid_from in proptest::option::of(0_u64..1_000_000),
        expires_at in proptest::option::of(0_u64..1_000_000),
        now in 0_u64..1_000_000,
        operation in arb_operation(),
        gate in arb_gate_evidence(),
    ) {
        let policy = make_policy(class, operations, relay_granted, 7, valid_from, expires_at);
        let expected_in_force =
            valid_from.is_none_or(|from| now >= from) && expires_at.is_none_or(|until| now < until);

        prop_assert_eq!(policy.in_force_at(now), expected_in_force);

        if let Some(from) = valid_from {
            if let Some(until) = expires_at {
                if from >= until {
                    prop_assert!(!policy.in_force_at(now));
                }
            }
        }

        let dir = operation.direction();
        prop_assert_eq!(
            decide(None, operation, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        if !expected_in_force || class == PeerClass::Unknown {
            prop_assert_eq!(
                decide(Some(&policy), operation, dir, &gate, now),
                Decision::Deny(DenyReason::UnknownPeer)
            );
        }
    }

    #[test]
    fn prop_accept_data_precedence_and_non_waivable_gate(
        class in arb_active_peer_class(),
        operations in arb_operations_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, operations.clone(), relay_granted, 2, None, None);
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
        if !gate.passed() {
            prop_assert!(!decision.is_allowed());
        }
    }

    #[test]
    fn prop_send_data_ignores_gate_and_enforces_class_before_config(
        class in arb_active_peer_class(),
        operations in arb_operations_set(),
        relay_granted in any::<bool>(),
        gate_a in arb_gate_evidence(),
        gate_b in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, operations.clone(), relay_granted, 3, None, None);
        let dec_a = decide(
            Some(&policy),
            Operation::SendData,
            Direction::Outbound,
            &gate_a,
            now,
        );
        let dec_b = decide(
            Some(&policy),
            Operation::SendData,
            Direction::Outbound,
            &gate_b,
            now,
        );

        prop_assert_eq!(dec_a, dec_b);

        let expected = match class {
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
        prop_assert_eq!(dec_a, expected);
    }

    #[test]
    fn prop_query_relay_and_never_granted_operations(
        class in arb_active_peer_class(),
        operations in arb_operations_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, operations, relay_granted, 4, None, None);

        let relay_dec = decide(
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
        prop_assert_eq!(relay_dec, expected_relay);

        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::CompletenessAuthority,
                Direction::Inbound,
                &gate,
                now,
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::CrossTenantAccess,
                Direction::Inbound,
                &gate,
                now,
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
    }

    #[test]
    fn prop_decision_helpers_and_stable_labels(
        class in arb_peer_class(),
        operations in arb_operations_set(),
        relay_granted in any::<bool>(),
        operation in arb_operation(),
        direction in arb_direction(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, operations, relay_granted, 5, None, None);
        let decision = decide(Some(&policy), operation, direction, &gate, now);

        prop_assert_eq!(decision.is_allowed(), decision.deny_reason().is_none());

        let class_label = class.as_str();
        let op_label = operation.as_str();
        prop_assert!(!class_label.is_empty());
        prop_assert!(class_label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        prop_assert!(!op_label.is_empty());
        prop_assert!(op_label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));

        if let Some(reason) = decision.deny_reason() {
            let reason_label = reason.as_str();
            prop_assert!(!reason_label.is_empty());
            prop_assert!(reason_label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        }
    }
}
