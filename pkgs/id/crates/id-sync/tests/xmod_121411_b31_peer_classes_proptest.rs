//! Property-based tests for `id_sync::federation::slices::b31_peer_classes`.
//!
//! Covers directional precedence (`WrongDirection` before unknown/policy checks),
//! unknown/expired/inverted-window fail-closed defaults, inbound `AcceptData`
//! class/config/gate invariants, outbound `SendData` and `QueryRelay` grant
//! invariants, non-delegable `CompletenessAuthority` and `CrossTenantAccess`
//! prohibitions, and `GateEvidence` / `Decision` / label helpers.

use std::collections::BTreeSet;

use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use proptest::prelude::*;

const ALL_CLASSES: [PeerClass; 4] = [
    PeerClass::FullyTrusted,
    PeerClass::SendOnly,
    PeerClass::AcceptSignedFrom,
    PeerClass::Unknown,
];

const NON_UNKNOWN_CLASSES: [PeerClass; 3] = [
    PeerClass::FullyTrusted,
    PeerClass::SendOnly,
    PeerClass::AcceptSignedFrom,
];

const ALL_OPERATIONS: [Operation; 5] = [
    Operation::AcceptData,
    Operation::SendData,
    Operation::QueryRelay,
    Operation::CompletenessAuthority,
    Operation::CrossTenantAccess,
];

fn class_strategy() -> impl Strategy<Value = PeerClass> {
    prop::sample::select(&ALL_CLASSES[..])
}

fn non_unknown_class_strategy() -> impl Strategy<Value = PeerClass> {
    prop::sample::select(&NON_UNKNOWN_CLASSES[..])
}

fn operation_strategy() -> impl Strategy<Value = Operation> {
    prop::sample::select(&ALL_OPERATIONS[..])
}

fn operations_set_strategy() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(operation_strategy(), 0..=5)
}

fn gate_strategy() -> impl Strategy<Value = GateEvidence> {
    (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(signature_valid, signer_authorized, semantically_valid, scope_authorized)| GateEvidence {
            signature_valid,
            signer_authorized,
            semantically_valid,
            scope_authorized,
        },
    )
}

const fn opposite(direction: Direction) -> Direction {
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
        peer_id: "peer-1".to_owned(),
        class,
        operations,
        relay_granted,
        scope: "scope-default".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_wrong_direction_precedes_unknown_peer_and_policy_checks(
        has_policy in any::<bool>(),
        class in class_strategy(),
        operations in operations_set_strategy(),
        relay_granted in any::<bool>(),
        valid_from in prop::option::of(any::<u64>()),
        expires_at in prop::option::of(any::<u64>()),
        operation in operation_strategy(),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, operations, relay_granted, valid_from, expires_at);
        let policy_ref = has_policy.then_some(&policy);
        let wrong_dir = opposite(operation.direction());

        let decision = decide(policy_ref, operation, wrong_dir, &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn prop_none_unknown_or_out_of_window_policy_yields_unknown_peer(
        class in non_unknown_class_strategy(),
        operations in operations_set_strategy(),
        relay_granted in any::<bool>(),
        operation in operation_strategy(),
        gate in gate_strategy(),
        start in 1u64..=(u64::MAX / 2),
        span in 1u64..=10_000,
    ) {
        let dir = operation.direction();

        // Missing policy always defaults to UnknownPeer.
        prop_assert_eq!(
            decide(None, operation, dir, &gate, start),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Explicit PeerClass::Unknown always defaults to UnknownPeer even when in force.
        let explicit_unknown = make_policy(
            PeerClass::Unknown,
            operations.clone(),
            relay_granted,
            Some(start),
            Some(start + span),
        );
        prop_assert!(explicit_unknown.in_force_at(start));
        prop_assert_eq!(
            decide(Some(&explicit_unknown), operation, dir, &gate, start),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Policy evaluated before valid_from or at/after expires_at fails closed to UnknownPeer.
        let bounded = make_policy(
            class,
            operations.clone(),
            relay_granted,
            Some(start),
            Some(start + span),
        );
        prop_assert!(!bounded.in_force_at(start - 1));
        prop_assert!(!bounded.in_force_at(start + span));
        prop_assert_eq!(
            decide(Some(&bounded), operation, dir, &gate, start - 1),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&bounded), operation, dir, &gate, start + span),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Inverted or empty half-open window [start, start] is never in force.
        let empty_window = make_policy(class, operations, relay_granted, Some(start), Some(start));
        prop_assert!(!empty_window.in_force_at(start));
        prop_assert_eq!(
            decide(Some(&empty_window), operation, dir, &gate, start),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn prop_accept_data_enforces_class_configuration_and_unwaivable_gate(
        class in non_unknown_class_strategy(),
        operations in operations_set_strategy(),
        relay_granted in any::<bool>(),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, operations.clone(), relay_granted, None, None);
        let decision = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);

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
    fn prop_send_data_and_query_relay_enforce_directional_and_grant_rules(
        class in non_unknown_class_strategy(),
        operations in operations_set_strategy(),
        relay_granted in any::<bool>(),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, operations.clone(), relay_granted, None, None);

        // Outbound SendData depends on class + configured operations, never gate evidence.
        let send_decision = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, now);
        let expected_send = match class {
            PeerClass::AcceptSignedFrom | PeerClass::Unknown => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if operations.contains(&Operation::SendData) {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotConfigured)
                }
            }
        };
        prop_assert_eq!(send_decision, expected_send);

        // Outbound QueryRelay checks class direction first, then separate relay_granted flag.
        let relay_decision = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
        let expected_relay = match class {
            PeerClass::AcceptSignedFrom | PeerClass::Unknown => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if relay_granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotGrantedByClass)
                }
            }
        };
        prop_assert_eq!(relay_decision, expected_relay);
    }

    #[test]
    fn prop_completeness_and_cross_tenant_are_never_granted_by_any_class(
        class in non_unknown_class_strategy(),
        relay_granted in any::<bool>(),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        let all_ops: BTreeSet<Operation> = ALL_OPERATIONS.into_iter().collect();
        let policy = make_policy(class, all_ops, relay_granted, None, None);

        for op in [Operation::CompletenessAuthority, Operation::CrossTenantAccess] {
            let decision = decide(Some(&policy), op, Direction::Inbound, &gate, now);
            prop_assert_eq!(decision, Decision::Deny(DenyReason::NotGrantedByClass));
        }
    }

    #[test]
    fn prop_gate_evidence_decision_and_label_invariants(
        gate in gate_strategy(),
        class in class_strategy(),
        operation in operation_strategy(),
    ) {
        // GateEvidence::passed() is equivalent to failed_count() == 0, with failed_count <= 4.
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        prop_assert!(GateEvidence::all_pass().passed());
        prop_assert_eq!(GateEvidence::all_pass().failed_count(), 0);
        prop_assert!(!GateEvidence::default().passed());
        prop_assert_eq!(GateEvidence::default().failed_count(), 4);

        // Labels are non-empty lowercase ASCII snake_case strings.
        for label in [
            class.as_str(),
            operation.as_str(),
            DenyReason::UnknownPeer.as_str(),
            DenyReason::NotConfigured.as_str(),
            DenyReason::ClassForbids.as_str(),
            DenyReason::GateNotPassed.as_str(),
            DenyReason::NotGrantedByClass.as_str(),
            DenyReason::WrongDirection.as_str(),
        ] {
            prop_assert!(!label.is_empty());
            prop_assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        }
    }
}
