//! Property-based tests for B31 directional peer-class policy matrix
//! (`b31_peer_classes.rs`).
//!
//! Verifies total equivalence against an independent specification oracle over
//! all combinations of `PeerClass`, `Operation`, `Direction`, `GateEvidence`,
//! `relay_granted`, configured operation subsets, and `[valid_from, expires_at)`
//! validity windows — including the invariant that `FullyTrusted` never bypasses
//! the gate and no class grants `CompletenessAuthority` or `CrossTenantAccess`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

#[path = "../src/federation/slices/b31_peer_classes.rs"]
mod b31_peer_classes;

use std::collections::BTreeSet;

use b31_peer_classes::{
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

fn ops_set_strategy() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(operation_strategy(), 0..=5)
}

fn policy_strategy() -> impl Strategy<Value = PeerPolicy> {
    (
        peer_class_strategy(),
        ops_set_strategy(),
        any::<bool>(),
        any::<u64>(),
        prop::option::of(0u64..10_000),
        prop::option::of(0u64..10_000),
    )
        .prop_map(
            |(class, operations, relay_granted, policy_version, valid_from, expires_at)| {
                PeerPolicy {
                    peer_id: "peer-proptest".to_string(),
                    class,
                    operations,
                    relay_granted,
                    scope: "scope-proptest".to_string(),
                    policy_version,
                    valid_from,
                    expires_at,
                }
            },
        )
}

proptest! {
    #[test]
    fn wrong_direction_always_takes_precedence_over_policy_and_gate(
        policy in prop::option::of(policy_strategy()),
        op in operation_strategy(),
        gate in gate_strategy(),
        now in 0u64..10_000,
    ) {
        let wrong_dir = match op.direction() {
            Direction::Inbound => Direction::Outbound,
            Direction::Outbound => Direction::Inbound,
        };
        prop_assert_eq!(
            decide(policy.as_ref(), op, wrong_dir, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );
    }

    #[test]
    fn unknown_or_out_of_window_policy_denies_every_valid_direction_operation(
        policy in policy_strategy(),
        op in operation_strategy(),
        gate in gate_strategy(),
        now in 0u64..10_000,
    ) {
        let dir = op.direction();
        // Absent policy always denies with UnknownPeer.
        prop_assert_eq!(
            decide(None, op, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        let expected_in_force = policy.valid_from.map_or(true, |f| now >= f)
            && policy.expires_at.map_or(true, |u| now < u);
        prop_assert_eq!(policy.in_force_at(now), expected_in_force);

        if !expected_in_force || policy.class == PeerClass::Unknown {
            prop_assert_eq!(
                decide(Some(&policy), op, dir, &gate, now),
                Decision::Deny(DenyReason::UnknownPeer)
            );
        }
    }

    #[test]
    fn fully_trusted_never_bypasses_gate_and_non_grantable_ops_never_allow(
        mut policy in policy_strategy(),
        gate in gate_strategy(),
        now in 0u64..10_000,
    ) {
        // Force policy in-force at `now`.
        policy.valid_from = Some(now);
        policy.expires_at = Some(now.saturating_add(1).max(now + 1));

        // CompletenessAuthority and CrossTenantAccess are never allowed for any non-Unknown class.
        if policy.class != PeerClass::Unknown {
            prop_assert_eq!(
                decide(
                    Some(&policy),
                    Operation::CompletenessAuthority,
                    Operation::CompletenessAuthority.direction(),
                    &gate,
                    now,
                ),
                Decision::Deny(DenyReason::NotGrantedByClass)
            );
            prop_assert_eq!(
                decide(
                    Some(&policy),
                    Operation::CrossTenantAccess,
                    Operation::CrossTenantAccess.direction(),
                    &gate,
                    now,
                ),
                Decision::Deny(DenyReason::NotGrantedByClass)
            );
        }

        // FullyTrusted with AcceptData configured still requires every gate check.
        policy.class = PeerClass::FullyTrusted;
        policy.operations.insert(Operation::AcceptData);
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
    fn directional_matrix_matches_independent_oracle(
        policy in prop::option::of(policy_strategy()),
        op in operation_strategy(),
        dir in direction_strategy(),
        gate in gate_strategy(),
        now in 0u64..10_000,
    ) {
        let actual = decide(policy.as_ref(), op, dir, &gate, now);

        let expected = if dir != op.direction() {
            Decision::Deny(DenyReason::WrongDirection)
        } else {
            match &policy {
                None => Decision::Deny(DenyReason::UnknownPeer),
                Some(p) if !p.in_force_at(now) || p.class == PeerClass::Unknown => {
                    Decision::Deny(DenyReason::UnknownPeer)
                }
                Some(p) => match op {
                    Operation::AcceptData => match p.class {
                        PeerClass::SendOnly | PeerClass::Unknown => {
                            Decision::Deny(DenyReason::ClassForbids)
                        }
                        PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                            if !p.operations.contains(&Operation::AcceptData) {
                                Decision::Deny(DenyReason::NotConfigured)
                            } else if !(gate.signature_valid
                                && gate.signer_authorized
                                && gate.semantically_valid
                                && gate.scope_authorized)
                            {
                                Decision::Deny(DenyReason::GateNotPassed)
                            } else {
                                Decision::Allow
                            }
                        }
                    },
                    Operation::SendData => match p.class {
                        PeerClass::AcceptSignedFrom | PeerClass::Unknown => {
                            Decision::Deny(DenyReason::ClassForbids)
                        }
                        PeerClass::FullyTrusted | PeerClass::SendOnly => {
                            if p.operations.contains(&Operation::SendData) {
                                Decision::Allow
                            } else {
                                Decision::Deny(DenyReason::NotConfigured)
                            }
                        }
                    },
                    Operation::QueryRelay => {
                        if p.class == PeerClass::AcceptSignedFrom {
                            Decision::Deny(DenyReason::ClassForbids)
                        } else if p.relay_granted {
                            Decision::Allow
                        } else {
                            Decision::Deny(DenyReason::NotGrantedByClass)
                        }
                    }
                    Operation::CompletenessAuthority | Operation::CrossTenantAccess => {
                        Decision::Deny(DenyReason::NotGrantedByClass)
                    }
                },
            }
        };

        prop_assert_eq!(actual, expected);
    }
}
