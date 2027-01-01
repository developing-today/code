//! Property-based tests for [`id_sync::federation::slices::b31_peer_classes`]
//! (slice B31, refs #10186).
//!
//! Covers direction gating precedence, unknown-peer and validity-window defaults,
//! universal signed-and-validated gate enforcement for inbound acceptance,
//! never-granted operations (`CompletenessAuthority`, `CrossTenantAccess`),
//! explicit relay grant precedence, outbound send independence from gate evidence,
//! and half-open validity windows near `u64::MAX`.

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
    (
        prop::bool::ANY,
        prop::bool::ANY,
        prop::bool::ANY,
        prop::bool::ANY,
    )
        .prop_map(
            |(signature_valid, signer_authorized, semantically_valid, scope_authorized)| {
                GateEvidence {
                    signature_valid,
                    signer_authorized,
                    semantically_valid,
                    scope_authorized,
                }
            },
        )
}

fn arb_operations_set() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(arb_operation(), 0..=5)
}

fn arb_policy() -> impl Strategy<Value = PeerPolicy> {
    (
        arb_peer_class(),
        arb_operations_set(),
        prop::bool::ANY,
        0_u64..=10,
        prop::option::of(0_u64..=100_000),
        prop::option::of(0_u64..=100_000),
    )
        .prop_map(
            |(class, operations, relay_granted, policy_version, valid_from, expires_at)| {
                PeerPolicy {
                    peer_id: String::from("peer-under-test"),
                    class,
                    operations,
                    relay_granted,
                    scope: String::from("scope-default"),
                    policy_version,
                    valid_from,
                    expires_at,
                }
            },
        )
}

const fn opposite(direction: Direction) -> Direction {
    match direction {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

proptest! {
    #[test]
    fn wrong_direction_always_denies_first(
        policy in prop::option::of(arb_policy()),
        operation in arb_operation(),
        gate in arb_gate(),
        now in 0_u64..=150_000,
    ) {
        let wrong = opposite(operation.direction());
        let decision = decide(policy.as_ref(), operation, wrong, &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn unknown_or_out_of_window_policy_defaults_to_unknown_peer(
        mut policy in arb_policy(),
        operation in arb_operation(),
        gate in arb_gate(),
        now in 0_u64..=150_000,
    ) {
        let dir = operation.direction();

        // Missing policy always yields UnknownPeer.
        prop_assert_eq!(
            decide(None, operation, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Explicit Unknown class always yields UnknownPeer.
        policy.class = PeerClass::Unknown;
        prop_assert_eq!(
            decide(Some(&policy), operation, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Out-of-window policy always yields UnknownPeer regardless of class.
        policy.class = PeerClass::FullyTrusted;
        if !policy.in_force_at(now) {
            prop_assert_eq!(
                decide(Some(&policy), operation, dir, &gate, now),
                Decision::Deny(DenyReason::UnknownPeer)
            );
        }
    }

    #[test]
    fn gate_is_never_waived_for_inbound_accept(
        class in prop_oneof![Just(PeerClass::FullyTrusted), Just(PeerClass::AcceptSignedFrom)],
        mut operations in arb_operations_set(),
        relay_granted in prop::bool::ANY,
        gate in arb_gate(),
        now in 0_u64..=100_000,
    ) {
        prop_assert_eq!(gate.failed_count() == 0, gate.passed());
        prop_assert!(gate.failed_count() <= 4);

        operations.insert(Operation::AcceptData);
        let policy = PeerPolicy {
            peer_id: String::from("peer-accept"),
            class,
            operations,
            relay_granted,
            scope: String::from("scope-default"),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };

        let decision = decide(
            Some(&policy),
            Operation::AcceptData,
            Direction::Inbound,
            &gate,
            now,
        );
        if gate.passed() {
            prop_assert_eq!(decision, Decision::Allow);
        } else {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::GateNotPassed));
        }
    }

    #[test]
    fn never_granted_operations_always_deny_for_in_force_peers(
        mut policy in arb_policy(),
        operation in prop_oneof![
            Just(Operation::CompletenessAuthority),
            Just(Operation::CrossTenantAccess),
        ],
        gate in arb_gate(),
        now in 0_u64..=100_000,
    ) {
        if policy.class == PeerClass::Unknown {
            policy.class = PeerClass::FullyTrusted;
        }
        policy.valid_from = None;
        policy.expires_at = None;
        policy.relay_granted = true;
        policy.operations.insert(operation);

        let decision = decide(Some(&policy), operation, Direction::Inbound, &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::NotGrantedByClass));
    }

    #[test]
    fn query_relay_requires_outbound_permitting_class_and_explicit_grant(
        mut policy in arb_policy(),
        gate in arb_gate(),
        now in 0_u64..=100_000,
    ) {
        if policy.class == PeerClass::Unknown {
            policy.class = PeerClass::FullyTrusted;
        }
        policy.valid_from = None;
        policy.expires_at = None;

        let decision = decide(
            Some(&policy),
            Operation::QueryRelay,
            Direction::Outbound,
            &gate,
            now,
        );
        match policy.class {
            PeerClass::AcceptSignedFrom => {
                prop_assert_eq!(decision, Decision::Deny(DenyReason::ClassForbids));
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if policy.relay_granted {
                    prop_assert_eq!(decision, Decision::Allow);
                } else {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::NotGrantedByClass));
                }
            }
            PeerClass::Unknown => unreachable!(),
        }
    }

    #[test]
    fn send_data_respects_class_and_configured_set_and_ignores_gate(
        mut policy in arb_policy(),
        gate_a in arb_gate(),
        gate_b in arb_gate(),
        now in 0_u64..=100_000,
    ) {
        if policy.class == PeerClass::Unknown {
            policy.class = PeerClass::SendOnly;
        }
        policy.valid_from = None;
        policy.expires_at = None;

        let d_a = decide(
            Some(&policy),
            Operation::SendData,
            Direction::Outbound,
            &gate_a,
            now,
        );
        let d_b = decide(
            Some(&policy),
            Operation::SendData,
            Direction::Outbound,
            &gate_b,
            now,
        );
        prop_assert_eq!(d_a, d_b, "outbound send must not depend on inbound gate evidence");

        match policy.class {
            PeerClass::AcceptSignedFrom => {
                prop_assert_eq!(d_a, Decision::Deny(DenyReason::ClassForbids));
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if policy.operations.contains(&Operation::SendData) {
                    prop_assert_eq!(d_a, Decision::Allow);
                } else {
                    prop_assert_eq!(d_a, Decision::Deny(DenyReason::NotConfigured));
                }
            }
            PeerClass::Unknown => unreachable!(),
        }
    }

    #[test]
    fn in_force_at_boundary_and_empty_window_fail_closed(
        valid_from in prop::option::of(any::<u64>()),
        expires_at in prop::option::of(any::<u64>()),
        now in any::<u64>(),
    ) {
        let policy = PeerPolicy {
            peer_id: String::from("peer-window"),
            class: PeerClass::FullyTrusted,
            operations: BTreeSet::new(),
            relay_granted: false,
            scope: String::from("scope-default"),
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
            prop_assert!(!policy.in_force_at(now), "inverted or empty window must fail closed");
        }
    }
}
