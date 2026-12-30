//! Property-based audit tests for `id_sync::federation::slices::b31_peer_classes` (slice B31).
//!
//! Produced by Run 203 (`Gemini 22:47:44 id-sync audit`, seed `e0240c507b370366`).
//! Refs #10186, Refs #4406, Refs #25105.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn direction_strategy() -> impl Strategy<Value = Direction> {
    prop_oneof![Just(Direction::Inbound), Just(Direction::Outbound)]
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

fn operations_set_strategy() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(operation_strategy(), 0..=5)
}

fn policy_strategy() -> impl Strategy<Value = PeerPolicy> {
    (
        peer_class_strategy(),
        operations_set_strategy(),
        any::<bool>(),
        0u64..100u64,
        prop::option::of(0u64..500u64),
        prop::option::of(0u64..500u64),
    )
        .prop_map(
            |(class, operations, relay_granted, policy_version, valid_from, expires_at)| {
                PeerPolicy {
                    peer_id: "peer-audit".to_owned(),
                    class,
                    operations,
                    relay_granted,
                    scope: "scope-audit".to_owned(),
                    policy_version,
                    valid_from,
                    expires_at,
                }
            },
        )
}

proptest! {
    #[test]
    fn prop_wrong_direction_always_precedes_all_other_checks(
        policy in prop::option::of(policy_strategy()),
        operation in operation_strategy(),
        gate in gate_strategy(),
        now in 0u64..500u64,
    ) {
        let wrong_dir = match operation.direction() {
            Direction::Inbound => Direction::Outbound,
            Direction::Outbound => Direction::Inbound,
        };
        let decision = decide(policy.as_ref(), operation, wrong_dir, &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn prop_unknown_peer_and_validity_window_default_deny(
        mut policy in policy_strategy(),
        has_policy in any::<bool>(),
        operation in operation_strategy(),
        gate in gate_strategy(),
        now in 0u64..500u64,
    ) {
        let dir = operation.direction();
        let expected_in_force = policy.valid_from.is_none_or(|from| now >= from)
            && policy.expires_at.is_none_or(|until| now < until);
        prop_assert_eq!(policy.in_force_at(now), expected_in_force);

        if let (Some(from), Some(until)) = (policy.valid_from, policy.expires_at) {
            if from >= until {
                prop_assert!(!policy.in_force_at(now));
            }
        }

        let pol_opt = if has_policy { Some(&policy) } else { None };
        let decision = decide(pol_opt, operation, dir, &gate, now);

        if !has_policy || !expected_in_force || policy.class == PeerClass::Unknown {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer));
        }

        // Explicit PeerClass::Unknown always yields UnknownPeer regardless of validity window.
        policy.class = PeerClass::Unknown;
        policy.valid_from = None;
        policy.expires_at = None;
        prop_assert_eq!(
            decide(Some(&policy), operation, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn prop_accept_data_requires_class_config_and_full_gate_never_waived(
        class in non_unknown_class_strategy(),
        operations in operations_set_strategy(),
        relay_granted in any::<bool>(),
        gate in gate_strategy(),
        now in 0u64..500u64,
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-accept".to_owned(),
            class,
            operations: operations.clone(),
            relay_granted,
            scope: "scope-accept".to_owned(),
            policy_version: 2,
            valid_from: Some(0),
            expires_at: Some(500),
        };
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
    fn prop_send_data_respects_class_and_config_ignoring_gate(
        class in non_unknown_class_strategy(),
        operations in operations_set_strategy(),
        relay_granted in any::<bool>(),
        gate_a in gate_strategy(),
        gate_b in gate_strategy(),
        now in 0u64..500u64,
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-send".to_owned(),
            class,
            operations: operations.clone(),
            relay_granted,
            scope: "scope-send".to_owned(),
            policy_version: 3,
            valid_from: None,
            expires_at: None,
        };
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
        // Gate evidence is never consulted for outbound sends.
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
        class in non_unknown_class_strategy(),
        operations in operations_set_strategy(),
        relay_granted in any::<bool>(),
        gate in gate_strategy(),
        now in 0u64..500u64,
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-relay".to_owned(),
            class,
            operations,
            relay_granted,
            scope: "scope-relay".to_owned(),
            policy_version: 4,
            valid_from: None,
            expires_at: None,
        };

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

        // CompletenessAuthority and CrossTenantAccess are never granted by any peer class.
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
    fn prop_gate_evidence_and_decision_helper_invariants(
        gate in gate_strategy(),
        policy in prop::option::of(policy_strategy()),
        operation in operation_strategy(),
        direction in direction_strategy(),
        now in 0u64..500u64,
    ) {
        let manual_failed = usize::from(!gate.signature_valid)
            + usize::from(!gate.signer_authorized)
            + usize::from(!gate.semantically_valid)
            + usize::from(!gate.scope_authorized);
        prop_assert_eq!(gate.failed_count(), manual_failed);
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);

        let dec = decide(policy.as_ref(), operation, direction, &gate, now);
        prop_assert_eq!(dec.is_allowed(), dec.deny_reason().is_none());

        let class_labels: BTreeSet<&str> = [
            PeerClass::FullyTrusted,
            PeerClass::SendOnly,
            PeerClass::AcceptSignedFrom,
            PeerClass::Unknown,
        ]
        .iter()
        .map(|c| c.as_str())
        .collect();
        prop_assert_eq!(class_labels.len(), 4);

        let op_labels: BTreeSet<&str> = [
            Operation::AcceptData,
            Operation::SendData,
            Operation::QueryRelay,
            Operation::CompletenessAuthority,
            Operation::CrossTenantAccess,
        ]
        .iter()
        .map(|o| o.as_str())
        .collect();
        prop_assert_eq!(op_labels.len(), 5);

        let deny_labels: BTreeSet<&str> = [
            DenyReason::UnknownPeer,
            DenyReason::NotConfigured,
            DenyReason::ClassForbids,
            DenyReason::GateNotPassed,
            DenyReason::NotGrantedByClass,
            DenyReason::WrongDirection,
        ]
        .iter()
        .map(|r| r.as_str())
        .collect();
        prop_assert_eq!(deny_labels.len(), 6);
    }
}
