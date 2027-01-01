//! Property-based integration tests for `id_sync::federation::slices::b31_peer_classes` (Refs #10186).
//!
//! Verifies the full directional peer-class policy matrix (statements S1.1–S1.11):
//! direction-check precedence, half-open and inverted validity windows, inbound
//! gate non-waiver for `FullyTrusted`, outbound gate-independence, `QueryRelay`
//! class-vs-grant precedence, universal denial of `CompletenessAuthority` and
//! `CrossTenantAccess`, and `GateEvidence` / label injectivity invariants.

#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashSet};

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

fn operation_strategy() -> impl Strategy<Value = Operation> {
    prop_oneof![
        Just(Operation::AcceptData),
        Just(Operation::SendData),
        Just(Operation::QueryRelay),
        Just(Operation::CompletenessAuthority),
        Just(Operation::CrossTenantAccess),
    ]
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

fn ops_strategy() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(operation_strategy(), 0..=5)
}

fn opposite(dir: Direction) -> Direction {
    match dir {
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
        peer_id: String::from("peer-matrix"),
        class,
        operations,
        relay_granted,
        scope: String::from("scope-main"),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #[test]
    fn prop_wrong_direction_precedes_unknown_and_policy_checks(
        has_policy in any::<bool>(),
        class in peer_class_strategy(),
        operations in ops_strategy(),
        relay_granted in any::<bool>(),
        valid_from in prop::option::of(any::<u64>()),
        expires_at in prop::option::of(any::<u64>()),
        operation in operation_strategy(),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, operations, relay_granted, valid_from, expires_at);
        let opt_policy = if has_policy { Some(&policy) } else { None };
        let verdict = decide(opt_policy, operation, opposite(operation.direction()), &gate, now);
        prop_assert_eq!(verdict, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!verdict.is_allowed());
        prop_assert_eq!(verdict.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn prop_validity_window_half_open_and_inverted_bounds_deny_as_unknown(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        valid_from in prop::option::of(any::<u64>()),
        expires_at in prop::option::of(any::<u64>()),
        operation in operation_strategy(),
        now in any::<u64>(),
    ) {
        let all_ops: BTreeSet<Operation> = [
            Operation::AcceptData,
            Operation::SendData,
            Operation::QueryRelay,
            Operation::CompletenessAuthority,
            Operation::CrossTenantAccess,
        ]
        .into_iter()
        .collect();
        let policy = make_policy(class, all_ops, true, valid_from, expires_at);

        let expected_in_force =
            valid_from.is_none_or(|f| now >= f) && expires_at.is_none_or(|u| now < u);
        prop_assert_eq!(policy.in_force_at(now), expected_in_force);

        if let (Some(f), Some(u)) = (valid_from, expires_at)
            && f >= u
        {
            prop_assert!(!policy.in_force_at(now));
        }

        let verdict = decide(
            Some(&policy),
            operation,
            operation.direction(),
            &GateEvidence::all_pass(),
            now,
        );
        if !expected_in_force {
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::UnknownPeer));
        } else {
            prop_assert_ne!(verdict, Decision::Deny(DenyReason::UnknownPeer));
        }
    }

    #[test]
    fn prop_accept_data_enforces_class_config_and_unwaivable_gate(
        class in peer_class_strategy(),
        operations in ops_strategy(),
        relay_granted in any::<bool>(),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, operations.clone(), relay_granted, None, None);
        let verdict = decide(
            Some(&policy),
            Operation::AcceptData,
            Direction::Inbound,
            &gate,
            now,
        );

        let expected = match class {
            PeerClass::Unknown => Decision::Deny(DenyReason::UnknownPeer),
            PeerClass::SendOnly => Decision::Deny(DenyReason::ClassForbids),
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
        prop_assert_eq!(verdict, expected);
    }

    #[test]
    fn prop_send_data_ignores_gate_and_enforces_class_and_config(
        class in peer_class_strategy(),
        operations in ops_strategy(),
        relay_granted in any::<bool>(),
        gate_a in gate_strategy(),
        gate_b in gate_strategy(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, operations.clone(), relay_granted, None, None);
        let verdict_a = decide(
            Some(&policy),
            Operation::SendData,
            Direction::Outbound,
            &gate_a,
            now,
        );
        let verdict_b = decide(
            Some(&policy),
            Operation::SendData,
            Direction::Outbound,
            &gate_b,
            now,
        );
        prop_assert_eq!(verdict_a, verdict_b);

        let expected = match class {
            PeerClass::Unknown => Decision::Deny(DenyReason::UnknownPeer),
            PeerClass::AcceptSignedFrom => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if operations.contains(&Operation::SendData) {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotConfigured)
                }
            }
        };
        prop_assert_eq!(verdict_a, expected);
    }

    #[test]
    fn prop_query_relay_enforces_class_then_explicit_grant(
        class in peer_class_strategy(),
        operations in ops_strategy(),
        relay_granted in any::<bool>(),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, operations, relay_granted, None, None);
        let verdict = decide(
            Some(&policy),
            Operation::QueryRelay,
            Direction::Outbound,
            &gate,
            now,
        );

        let expected = match class {
            PeerClass::Unknown => Decision::Deny(DenyReason::UnknownPeer),
            PeerClass::AcceptSignedFrom => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if relay_granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotGrantedByClass)
                }
            }
        };
        prop_assert_eq!(verdict, expected);
    }

    #[test]
    fn prop_completeness_and_cross_tenant_never_granted_by_any_class(
        class in peer_class_strategy(),
        operations in ops_strategy(),
        relay_granted in any::<bool>(),
        operation in prop_oneof![
            Just(Operation::CompletenessAuthority),
            Just(Operation::CrossTenantAccess),
        ],
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, operations, relay_granted, None, None);
        let verdict = decide(
            Some(&policy),
            operation,
            operation.direction(),
            &gate,
            now,
        );
        prop_assert!(!verdict.is_allowed());
        let expected = if class == PeerClass::Unknown {
            Decision::Deny(DenyReason::UnknownPeer)
        } else {
            Decision::Deny(DenyReason::NotGrantedByClass)
        };
        prop_assert_eq!(verdict, expected);
    }

    #[test]
    fn prop_gate_evidence_and_label_invariants(gate in gate_strategy()) {
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        prop_assert_eq!(gate.passed(), gate == GateEvidence::all_pass());

        let class_labels: HashSet<&str> = [
            PeerClass::FullyTrusted.as_str(),
            PeerClass::SendOnly.as_str(),
            PeerClass::AcceptSignedFrom.as_str(),
            PeerClass::Unknown.as_str(),
        ]
        .into_iter()
        .collect();
        prop_assert_eq!(class_labels.len(), 4);

        let op_labels: HashSet<&str> = [
            Operation::AcceptData.as_str(),
            Operation::SendData.as_str(),
            Operation::QueryRelay.as_str(),
            Operation::CompletenessAuthority.as_str(),
            Operation::CrossTenantAccess.as_str(),
        ]
        .into_iter()
        .collect();
        prop_assert_eq!(op_labels.len(), 5);

        let deny_labels: HashSet<&str> = [
            DenyReason::UnknownPeer.as_str(),
            DenyReason::NotConfigured.as_str(),
            DenyReason::ClassForbids.as_str(),
            DenyReason::GateNotPassed.as_str(),
            DenyReason::NotGrantedByClass.as_str(),
            DenyReason::WrongDirection.as_str(),
        ]
        .into_iter()
        .collect();
        prop_assert_eq!(deny_labels.len(), 6);
    }
}
