#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::federation::slices::b31_peer_classes`] (Run 116).
//!
//! Covers `GateEvidence` failure-count/pass duality, `PeerPolicy::in_force_at` half-open
//! validity boundaries, fail-closed `WrongDirection` and `UnknownPeer` precedence, non-waivable
//! gate checks for `AcceptData` (even under `FullyTrusted`), directional class prohibitions
//! (`SendOnly` inbound, `AcceptSignedFrom` outbound/relay), non-escalation for
//! `CompletenessAuthority` and `CrossTenantAccess`, and `Decision` / `.as_str()` invariants.
//!
//! Refs #10186.

use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use proptest::prelude::*;

fn arb_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::Unknown),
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

fn arb_policy() -> impl Strategy<Value = PeerPolicy> {
    (
        arb_class(),
        prop::collection::btree_set(arb_operation(), 0..=5),
        any::<bool>(),
        any::<u64>(),
        proptest::option::of(0u64..10_000),
        proptest::option::of(0u64..10_000),
    )
        .prop_map(
            |(class, operations, relay_granted, policy_version, valid_from, expires_at)| {
                PeerPolicy {
                    peer_id: "peer-1".to_owned(),
                    class,
                    operations,
                    relay_granted,
                    scope: "scope-1".to_owned(),
                    policy_version,
                    valid_from,
                    expires_at,
                }
            },
        )
}

fn opposite_direction(d: Direction) -> Direction {
    match d {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

proptest! {
    #[test]
    fn gate_evidence_passed_and_failed_count_duality(gate in arb_gate()) {
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        if gate == GateEvidence::all_pass() {
            prop_assert!(gate.passed());
            prop_assert_eq!(gate.failed_count(), 0);
        }
    }

    #[test]
    fn policy_validity_window_and_fail_closed_defaults(
        policy in arb_policy(),
        op in arb_operation(),
        gate in arb_gate(),
        now in 0u64..12_000,
    ) {
        let expected_in_force = policy.valid_from.is_none_or(|from| now >= from)
            && policy.expires_at.is_none_or(|until| now < until);
        prop_assert_eq!(policy.in_force_at(now), expected_in_force);

        // Wrong direction always yields WrongDirection, regardless of policy or gate.
        let wrong_dir = opposite_direction(op.direction());
        prop_assert_eq!(
            decide(Some(&policy), op, wrong_dir, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );
        prop_assert_eq!(
            decide(None, op, wrong_dir, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );

        // Missing policy, Unknown class, or out-of-window timestamp yields UnknownPeer.
        prop_assert_eq!(
            decide(None, op, op.direction(), &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        if !expected_in_force || policy.class == PeerClass::Unknown {
            prop_assert_eq!(
                decide(Some(&policy), op, op.direction(), &gate, now),
                Decision::Deny(DenyReason::UnknownPeer)
            );
        }
    }

    #[test]
    fn gate_is_never_waived_and_non_escalatable_ops_never_allow(
        mut policy in arb_policy(),
        gate in arb_gate(),
        op in arb_operation(),
        dir in arb_direction(),
    ) {
        // Force policy to be in force at now = 5000.
        policy.valid_from = Some(0);
        policy.expires_at = Some(10_000);
        let now = 5_000;

        let verdict = decide(Some(&policy), op, dir, &gate, now);
        prop_assert_eq!(verdict.is_allowed(), verdict.deny_reason().is_none());
        if let Some(reason) = verdict.deny_reason() {
            prop_assert!(!reason.as_str().is_empty());
        }
        prop_assert!(!policy.class.as_str().is_empty());
        prop_assert!(!op.as_str().is_empty());

        // AcceptData can NEVER be allowed if gate did not pass, even for FullyTrusted.
        if op == Operation::AcceptData && !gate.passed() {
            prop_assert!(!verdict.is_allowed());
        }

        // CompletenessAuthority and CrossTenantAccess are NEVER allowed by any class.
        if matches!(
            op,
            Operation::CompletenessAuthority | Operation::CrossTenantAccess
        ) {
            prop_assert!(!verdict.is_allowed());
            if dir == op.direction() && policy.class != PeerClass::Unknown {
                prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotGrantedByClass));
            }
        }
    }

    #[test]
    fn directional_class_matrix_exact_rules(
        class in arb_class(),
        operations in prop::collection::btree_set(arb_operation(), 0..=5),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-matrix".to_owned(),
            class,
            operations: operations.clone(),
            relay_granted,
            scope: "scope-matrix".to_owned(),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };
        let now = 100;

        // AcceptData
        let accept = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
        let expected_accept = match class {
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
        prop_assert_eq!(accept, expected_accept);

        // SendData
        let send = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, now);
        let expected_send = match class {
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
        prop_assert_eq!(send, expected_send);

        // QueryRelay
        let relay = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
        let expected_relay = match class {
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
        prop_assert_eq!(relay, expected_relay);
    }
}
