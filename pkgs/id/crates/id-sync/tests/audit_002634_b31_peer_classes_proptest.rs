//! Property-based and boundary tests for `id_sync::federation::slices::b31_peer_classes`
//! (slice B31, directional peer-class policy matrix and unknown-peer default, Refs #10186).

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

const ALL_OPERATIONS: [Operation; 5] = [
    Operation::AcceptData,
    Operation::SendData,
    Operation::QueryRelay,
    Operation::CompletenessAuthority,
    Operation::CrossTenantAccess,
];

const ALL_DENY_REASONS: [DenyReason; 6] = [
    DenyReason::UnknownPeer,
    DenyReason::NotConfigured,
    DenyReason::ClassForbids,
    DenyReason::GateNotPassed,
    DenyReason::NotGrantedByClass,
    DenyReason::WrongDirection,
];

const fn opposite_direction(direction: Direction) -> Direction {
    match direction {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

fn arb_peer_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::Unknown),
    ]
}

fn arb_non_unknown_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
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

fn arb_operations_set() -> impl Strategy<Value = BTreeSet<Operation>> {
    proptest::collection::btree_set(arb_operation(), 0..=5)
}

fn arb_time_bound() -> impl Strategy<Value = Option<u64>> {
    prop_oneof![
        Just(None),
        Just(Some(0)),
        Just(Some(1)),
        Just(Some(100)),
        Just(Some(u64::MAX - 1)),
        Just(Some(u64::MAX)),
        any::<u64>().prop_map(Some),
    ]
}

fn arb_peer_policy() -> impl Strategy<Value = PeerPolicy> {
    (
        arb_peer_class(),
        arb_operations_set(),
        any::<bool>(),
        any::<u64>(),
        arb_time_bound(),
        arb_time_bound(),
    )
        .prop_map(
            |(class, operations, relay_granted, policy_version, valid_from, expires_at)| {
                PeerPolicy {
                    peer_id: String::from("peer-prop"),
                    class,
                    operations,
                    relay_granted,
                    scope: String::from("scope-prop"),
                    policy_version,
                    valid_from,
                    expires_at,
                }
            },
        )
}

fn make_active_policy(
    class: PeerClass,
    operations: BTreeSet<Operation>,
    relay_granted: bool,
    policy_version: u64,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: String::from("peer-active"),
        class,
        operations,
        relay_granted,
        scope: String::from("scope-active"),
        policy_version,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    #[test]
    fn wrong_direction_precedes_all_other_checks(
        policy in proptest::option::of(arb_peer_policy()),
        operation in arb_operation(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let decision = decide(
            policy.as_ref(),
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
    fn unknown_or_out_of_window_policy_defaults_to_unknown_peer(
        policy in arb_peer_policy(),
        operation in arb_operation(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let dir = operation.direction();

        // No policy at all always denies as UnknownPeer.
        prop_assert_eq!(
            decide(None, operation, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Explicit PeerClass::Unknown or outside validity window denies as UnknownPeer.
        if policy.class == PeerClass::Unknown || !policy.in_force_at(now) {
            prop_assert_eq!(
                decide(Some(&policy), operation, dir, &gate, now),
                Decision::Deny(DenyReason::UnknownPeer)
            );
        }
    }

    #[test]
    fn validity_window_is_half_open_and_fails_closed_when_inverted(
        valid_from in arb_time_bound(),
        expires_at in arb_time_bound(),
        now in any::<u64>(),
    ) {
        let policy = PeerPolicy {
            peer_id: String::from("peer-window"),
            class: PeerClass::FullyTrusted,
            operations: BTreeSet::from([Operation::AcceptData, Operation::SendData]),
            relay_granted: true,
            scope: String::from("scope-window"),
            policy_version: 1,
            valid_from,
            expires_at,
        };

        let expected = valid_from.is_none_or(|from| now >= from)
            && expires_at.is_none_or(|until| now < until);
        prop_assert_eq!(policy.in_force_at(now), expected);

        if let (Some(from), Some(until)) = (valid_from, expires_at)
            && from >= until
        {
            prop_assert!(!policy.in_force_at(now));
            prop_assert!(!policy.in_force_at(from));
            prop_assert!(!policy.in_force_at(until));
        }
    }

    #[test]
    fn accept_data_enforces_class_then_config_then_full_gate(
        class in arb_non_unknown_class(),
        operations in arb_operations_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let policy = make_active_policy(class, operations.clone(), relay_granted, 1);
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
    fn send_data_ignores_gate_and_enforces_class_then_config(
        class in arb_non_unknown_class(),
        operations in arb_operations_set(),
        relay_granted in any::<bool>(),
        gate_a in arb_gate_evidence(),
        gate_b in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let policy = make_active_policy(class, operations.clone(), relay_granted, 1);
        let decision_a = decide(
            Some(&policy),
            Operation::SendData,
            Direction::Outbound,
            &gate_a,
            now,
        );
        let decision_b = decide(
            Some(&policy),
            Operation::SendData,
            Direction::Outbound,
            &gate_b,
            now,
        );
        prop_assert_eq!(decision_a, decision_b);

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
        prop_assert_eq!(decision_a, expected);
    }

    #[test]
    fn query_relay_and_non_class_operations_preserve_invariants(
        class in arb_non_unknown_class(),
        operations in arb_operations_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let policy = make_active_policy(class, operations, relay_granted, 1);

        // CompletenessAuthority and CrossTenantAccess are never granted by any class.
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

        // QueryRelay: AcceptSignedFrom is class-forbidden even with relay_granted;
        // FullyTrusted and SendOnly allow iff relay_granted is true.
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
    }

    #[test]
    fn gate_evidence_passed_matches_zero_failed_count(gate in arb_gate_evidence()) {
        let failed = gate.failed_count();
        prop_assert!(failed <= 4);
        prop_assert_eq!(gate.passed(), failed == 0);

        // Clearing any single true check must increment failed_count by 1 and fail the gate.
        if gate.signature_valid {
            let mut flipped = gate;
            flipped.signature_valid = false;
            prop_assert!(!flipped.passed());
            prop_assert_eq!(flipped.failed_count(), failed + 1);
        }
        if gate.signer_authorized {
            let mut flipped = gate;
            flipped.signer_authorized = false;
            prop_assert!(!flipped.passed());
            prop_assert_eq!(flipped.failed_count(), failed + 1);
        }
        if gate.semantically_valid {
            let mut flipped = gate;
            flipped.semantically_valid = false;
            prop_assert!(!flipped.passed());
            prop_assert_eq!(flipped.failed_count(), failed + 1);
        }
        if gate.scope_authorized {
            let mut flipped = gate;
            flipped.scope_authorized = false;
            prop_assert!(!flipped.passed());
            prop_assert_eq!(flipped.failed_count(), failed + 1);
        }
    }

    #[test]
    fn policy_snapshot_demotion_takes_effect_immediately(
        version in any::<u64>(),
        now in any::<u64>(),
    ) {
        let all_ops = BTreeSet::from(ALL_OPERATIONS);
        let gate = GateEvidence::all_pass();

        let trusted = make_active_policy(PeerClass::FullyTrusted, all_ops.clone(), true, version);
        prop_assert_eq!(
            decide(Some(&trusted), Operation::AcceptData, Direction::Inbound, &gate, now),
            Decision::Allow
        );
        prop_assert_eq!(
            decide(Some(&trusted), Operation::SendData, Direction::Outbound, &gate, now),
            Decision::Allow
        );
        prop_assert_eq!(
            decide(Some(&trusted), Operation::QueryRelay, Direction::Outbound, &gate, now),
            Decision::Allow
        );

        let demoted_send_only = make_active_policy(
            PeerClass::SendOnly,
            all_ops.clone(),
            true,
            version.saturating_add(1),
        );
        prop_assert_eq!(
            decide(
                Some(&demoted_send_only),
                Operation::AcceptData,
                Direction::Inbound,
                &gate,
                now,
            ),
            Decision::Deny(DenyReason::ClassForbids)
        );
        prop_assert_eq!(
            decide(
                Some(&demoted_send_only),
                Operation::SendData,
                Direction::Outbound,
                &gate,
                now,
            ),
            Decision::Allow
        );

        let demoted_accept_only = make_active_policy(
            PeerClass::AcceptSignedFrom,
            all_ops.clone(),
            true,
            version.saturating_add(2),
        );
        prop_assert_eq!(
            decide(
                Some(&demoted_accept_only),
                Operation::SendData,
                Direction::Outbound,
                &gate,
                now,
            ),
            Decision::Deny(DenyReason::ClassForbids)
        );
        prop_assert_eq!(
            decide(
                Some(&demoted_accept_only),
                Operation::QueryRelay,
                Direction::Outbound,
                &gate,
                now,
            ),
            Decision::Deny(DenyReason::ClassForbids)
        );

        let revoked = make_active_policy(
            PeerClass::Unknown,
            all_ops,
            true,
            version.saturating_add(3),
        );
        for op in ALL_OPERATIONS {
            prop_assert_eq!(
                decide(Some(&revoked), op, op.direction(), &gate, now),
                Decision::Deny(DenyReason::UnknownPeer)
            );
        }
    }
}

#[test]
fn vocabulary_labels_and_decision_helpers_are_consistent() {
    let class_labels: BTreeSet<&str> = ALL_CLASSES.iter().map(|c| c.as_str()).collect();
    assert_eq!(class_labels.len(), ALL_CLASSES.len());
    for label in &class_labels {
        assert!(!label.is_empty());
        assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
    }

    let op_labels: BTreeSet<&str> = ALL_OPERATIONS.iter().map(|o| o.as_str()).collect();
    assert_eq!(op_labels.len(), ALL_OPERATIONS.len());
    for label in &op_labels {
        assert!(!label.is_empty());
        assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
    }

    let deny_labels: BTreeSet<&str> = ALL_DENY_REASONS.iter().map(|r| r.as_str()).collect();
    assert_eq!(deny_labels.len(), ALL_DENY_REASONS.len());
    for label in &deny_labels {
        assert!(!label.is_empty());
        assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
    }

    assert!(Decision::Allow.is_allowed());
    assert_eq!(Decision::Allow.deny_reason(), None);
    for reason in ALL_DENY_REASONS {
        let decision = Decision::Deny(reason);
        assert!(!decision.is_allowed());
        assert_eq!(decision.deny_reason(), Some(reason));
        assert!(!format!("{decision:?}").is_empty());
    }

    // Extreme u64::MAX validity window edge checks.
    let at_max = PeerPolicy {
        peer_id: String::from("peer-max"),
        class: PeerClass::FullyTrusted,
        operations: BTreeSet::from([Operation::SendData]),
        relay_granted: false,
        scope: String::from("scope-max"),
        policy_version: u64::MAX,
        valid_from: Some(u64::MAX),
        expires_at: None,
    };
    assert!(!at_max.in_force_at(u64::MAX - 1));
    assert!(at_max.in_force_at(u64::MAX));

    let expires_at_max = PeerPolicy {
        valid_from: Some(0),
        expires_at: Some(u64::MAX),
        ..at_max
    };
    assert!(expires_at_max.in_force_at(0));
    assert!(expires_at_max.in_force_at(u64::MAX - 1));
    assert!(!expires_at_max.in_force_at(u64::MAX));
}
