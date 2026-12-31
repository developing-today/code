//! Property-based tests for `id_sync::federation::slices::b31_peer_classes`.
//!
//! Covers directional precedence (`WrongDirection`), restrictive unknown-peer
//! defaults and validity-window boundaries (`valid_from` inclusive,
//! `expires_at` exclusive), `GateEvidence` invariants, non-waivable inbound
//! gate enforcement even for `FullyTrusted`, outbound send gate-independence,
//! separate `QueryRelay` grant semantics, never-granted authority operations,
//! and decision helper / label consistency.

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

fn arb_class() -> impl Strategy<Value = PeerClass> {
    (0..ALL_CLASSES.len()).prop_map(|idx| ALL_CLASSES[idx])
}

fn arb_non_unknown_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
    ]
}

fn arb_operation() -> impl Strategy<Value = Operation> {
    (0..ALL_OPERATIONS.len()).prop_map(|idx| ALL_OPERATIONS[idx])
}

fn arb_direction() -> impl Strategy<Value = Direction> {
    prop_oneof![Just(Direction::Inbound), Just(Direction::Outbound)]
}

fn opposite_direction(dir: Direction) -> Direction {
    match dir {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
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

fn arb_operations_set() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(arb_operation(), 0..=5)
}

fn arb_policy() -> impl Strategy<Value = PeerPolicy> {
    (
        "[a-z0-9-]{3,12}",
        arb_class(),
        arb_operations_set(),
        any::<bool>(),
        "[a-z0-9/]{3,12}",
        any::<u64>(),
        prop::option::of(0_u64..10_000),
        prop::option::of(0_u64..10_000),
    )
        .prop_map(
            |(
                peer_id,
                class,
                operations,
                relay_granted,
                scope,
                policy_version,
                valid_from,
                expires_at,
            )| PeerPolicy {
                peer_id,
                class,
                operations,
                relay_granted,
                scope,
                policy_version,
                valid_from,
                expires_at,
            },
        )
}

fn arb_active_policy(
    class: impl Strategy<Value = PeerClass>,
    now: u64,
) -> impl Strategy<Value = PeerPolicy> {
    (
        "[a-z0-9-]{3,12}",
        class,
        arb_operations_set(),
        any::<bool>(),
        "[a-z0-9/]{3,12}",
        any::<u64>(),
        prop::option::of(0_u64..=now),
        prop::option::of(now.saturating_add(1)..=now.saturating_add(10_000)),
    )
        .prop_map(
            |(
                peer_id,
                class,
                operations,
                relay_granted,
                scope,
                policy_version,
                valid_from,
                expires_at,
            )| PeerPolicy {
                peer_id,
                class,
                operations,
                relay_granted,
                scope,
                policy_version,
                valid_from,
                expires_at,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn wrong_direction_always_takes_precedence(
        policy in prop::option::of(arb_policy()),
        operation in arb_operation(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let wrong_dir = opposite_direction(operation.direction());
        let decision = decide(policy.as_ref(), operation, wrong_dir, &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn unknown_or_out_of_window_policy_defaults_to_unknown_peer(
        mut policy in arb_policy(),
        operation in arb_operation(),
        gate in arb_gate(),
        now in 1_u64..10_000,
    ) {
        let dir = operation.direction();

        // Missing policy always yields UnknownPeer.
        prop_assert_eq!(
            decide(None, operation, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Explicit PeerClass::Unknown always yields UnknownPeer.
        policy.class = PeerClass::Unknown;
        policy.valid_from = None;
        policy.expires_at = None;
        prop_assert!(policy.in_force_at(now));
        prop_assert_eq!(
            decide(Some(&policy), operation, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Before valid_from (exclusive) yields UnknownPeer.
        policy.class = PeerClass::FullyTrusted;
        policy.valid_from = Some(now.saturating_add(1));
        policy.expires_at = None;
        prop_assert!(!policy.in_force_at(now));
        prop_assert_eq!(
            decide(Some(&policy), operation, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // At or after expires_at yields UnknownPeer (valid_from inclusive, expires_at exclusive).
        policy.valid_from = Some(0);
        policy.expires_at = Some(now);
        prop_assert!(!policy.in_force_at(now));
        prop_assert!(policy.in_force_at(now - 1));
        prop_assert_eq!(
            decide(Some(&policy), operation, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn gate_evidence_passed_and_failed_count_match(gate in arb_gate()) {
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
    fn accept_data_never_waives_gate_and_enforces_precedence(
        policy in arb_active_policy(arb_non_unknown_class(), 5_000),
        gate in arb_gate(),
    ) {
        let decision = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, 5_000);
        let expected = match policy.class {
            PeerClass::SendOnly | PeerClass::Unknown => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                if !policy.operations.contains(&Operation::AcceptData) {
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
    fn send_data_ignores_gate_and_enforces_class_and_config(
        policy in arb_active_policy(arb_non_unknown_class(), 5_000),
        gate_a in arb_gate(),
        gate_b in arb_gate(),
    ) {
        let dec_a = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate_a, 5_000);
        let dec_b = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate_b, 5_000);
        prop_assert_eq!(dec_a, dec_b);

        let expected = match policy.class {
            PeerClass::AcceptSignedFrom | PeerClass::Unknown => {
                Decision::Deny(DenyReason::ClassForbids)
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if policy.operations.contains(&Operation::SendData) {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotConfigured)
                }
            }
        };
        prop_assert_eq!(dec_a, expected);
    }

    #[test]
    fn query_relay_and_never_granted_operations(
        policy in arb_active_policy(arb_non_unknown_class(), 5_000),
        gate in arb_gate(),
    ) {
        let relay = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, 5_000);
        let expected_relay = if policy.class == PeerClass::AcceptSignedFrom {
            Decision::Deny(DenyReason::ClassForbids)
        } else if policy.relay_granted {
            Decision::Allow
        } else {
            Decision::Deny(DenyReason::NotGrantedByClass)
        };
        prop_assert_eq!(relay, expected_relay);

        // CompletenessAuthority and CrossTenantAccess are never granted by any peer class.
        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::CompletenessAuthority,
                Direction::Inbound,
                &gate,
                5_000,
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::CrossTenantAccess,
                Direction::Inbound,
                &gate,
                5_000,
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
    }

    #[test]
    fn decision_helpers_and_labels_are_consistent(
        policy in prop::option::of(arb_policy()),
        operation in arb_operation(),
        direction in arb_direction(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let decision = decide(policy.as_ref(), operation, direction, &gate, now);
        prop_assert_eq!(decision.is_allowed(), decision.deny_reason().is_none());
        if let Some(reason) = decision.deny_reason() {
            let label = reason.as_str();
            prop_assert!(!label.is_empty());
            prop_assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        }
        let op_label = operation.as_str();
        prop_assert!(!op_label.is_empty());
        prop_assert!(op_label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        if let Some(ref p) = policy {
            let class_label = p.class.as_str();
            prop_assert!(!class_label.is_empty());
            prop_assert!(class_label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        }
    }
}
