//! Integration property-based tests for
//! [`id_sync::federation::slices::b31_peer_classes`].
//!
//! Audited slice: `pkgs/id/crates/id-sync/src/federation/slices/b31_peer_classes.rs`
//! (Run 83, `#55`).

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
        0_u64..100,
        prop::option::of(0_u64..1_000),
        prop::option::of(0_u64..1_000),
    )
        .prop_map(
            |(class, operations, relay_granted, policy_version, valid_from, expires_at)| {
                PeerPolicy {
                    peer_id: "peer-1".to_owned(),
                    class,
                    operations,
                    relay_granted,
                    scope: "scope-default".to_owned(),
                    policy_version,
                    valid_from,
                    expires_at,
                }
            },
        )
}

const fn opposite(dir: Direction) -> Direction {
    match dir {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// Evaluating any operation in its opposite direction always fails closed
    /// with `DenyReason::WrongDirection`, taking precedence over every other rule.
    #[test]
    fn wrong_direction_always_takes_precedence(
        policy in prop::option::of(policy_strategy()),
        op in operation_strategy(),
        gate in gate_strategy(),
        now in 0_u64..1_200,
    ) {
        let decision = decide(policy.as_ref(), op, opposite(op.direction()), &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
    }

    /// Missing policy, `PeerClass::Unknown`, or out-of-window timestamps
    /// always yield `DenyReason::UnknownPeer` when direction matches.
    #[test]
    fn unknown_or_out_of_window_policy_defaults_to_unknown_peer(
        policy in prop::option::of(policy_strategy()),
        op in operation_strategy(),
        gate in gate_strategy(),
        now in 0_u64..1_200,
    ) {
        let effective_unknown = match &policy {
            None => true,
            Some(p) => !p.in_force_at(now) || p.class == PeerClass::Unknown,
        };
        let decision = decide(policy.as_ref(), op, op.direction(), &gate, now);
        if effective_unknown {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer));
        } else {
            prop_assert_ne!(decision, Decision::Deny(DenyReason::UnknownPeer));
        }
    }

    /// `FullyTrusted` never waives the universal gate or explicit operation
    /// configuration, and `CompletenessAuthority`/`CrossTenantAccess` are
    /// never granted by any class.
    #[test]
    fn fully_trusted_never_waives_gate_and_privileged_ops_never_granted(
        ops in operations_set_strategy(),
        relay_granted in any::<bool>(),
        gate in gate_strategy(),
        now in 100_u64..500,
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-trusted".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: ops.clone(),
            relay_granted,
            scope: "scope-main".to_owned(),
            policy_version: 1,
            valid_from: Some(50),
            expires_at: Some(600),
        };

        let accept = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
        let expected_accept = if !ops.contains(&Operation::AcceptData) {
            Decision::Deny(DenyReason::NotConfigured)
        } else if !gate.passed() {
            Decision::Deny(DenyReason::GateNotPassed)
        } else {
            Decision::Allow
        };
        prop_assert_eq!(accept, expected_accept);

        let send = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, now);
        let expected_send = if ops.contains(&Operation::SendData) {
            Decision::Allow
        } else {
            Decision::Deny(DenyReason::NotConfigured)
        };
        prop_assert_eq!(send, expected_send);

        let relay = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
        let expected_relay = if relay_granted {
            Decision::Allow
        } else {
            Decision::Deny(DenyReason::NotGrantedByClass)
        };
        prop_assert_eq!(relay, expected_relay);

        prop_assert_eq!(
            decide(Some(&policy), Operation::CompletenessAuthority, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
        prop_assert_eq!(
            decide(Some(&policy), Operation::CrossTenantAccess, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
    }

    /// Directional classes enforce strict one-way boundaries: `SendOnly`
    /// always forbids inbound `AcceptData`, and `AcceptSignedFrom` always
    /// forbids outbound `SendData` and `QueryRelay`.
    #[test]
    fn directional_classes_enforce_one_way_boundaries(
        ops in operations_set_strategy(),
        relay_granted in any::<bool>(),
        gate in gate_strategy(),
        now in 0_u64..1_000,
    ) {
        let send_only = PeerPolicy {
            peer_id: "peer-send".to_owned(),
            class: PeerClass::SendOnly,
            operations: ops.clone(),
            relay_granted,
            scope: "scope-main".to_owned(),
            policy_version: 2,
            valid_from: None,
            expires_at: None,
        };
        prop_assert_eq!(
            decide(Some(&send_only), Operation::AcceptData, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::ClassForbids)
        );

        let accept_only = PeerPolicy {
            peer_id: "peer-accept".to_owned(),
            class: PeerClass::AcceptSignedFrom,
            operations: ops,
            relay_granted,
            scope: "scope-main".to_owned(),
            policy_version: 3,
            valid_from: None,
            expires_at: None,
        };
        prop_assert_eq!(
            decide(Some(&accept_only), Operation::SendData, Direction::Outbound, &gate, now),
            Decision::Deny(DenyReason::ClassForbids)
        );
        prop_assert_eq!(
            decide(Some(&accept_only), Operation::QueryRelay, Direction::Outbound, &gate, now),
            Decision::Deny(DenyReason::ClassForbids)
        );
    }

    /// `GateEvidence::passed()` is true iff `failed_count() == 0`, and
    /// `failed_count()` is always bounded by 4.
    #[test]
    fn gate_evidence_passed_and_failed_count_invariants(gate in gate_strategy()) {
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        if gate == GateEvidence::all_pass() {
            prop_assert!(gate.passed());
            prop_assert_eq!(gate.failed_count(), 0);
        }
    }
}
