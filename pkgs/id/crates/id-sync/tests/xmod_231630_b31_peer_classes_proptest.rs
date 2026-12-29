//! Property-based tests for `id_sync::federation::slices::b31_peer_classes`.
//!
//! Exhaustively exercises the directional peer-class policy matrix:
//! wrong-direction precedence, unknown/out-of-window default-deny,
//! inbound gate non-bypassability (including for `FullyTrusted`),
//! outbound send independence from inbound gate evidence, explicit
//! `relay_granted` + class gating for `QueryRelay`, unconditional denial
//! of `CompletenessAuthority` and `CrossTenantAccess`, `GateEvidence`
//! failure counts, and half-open validity-window boundaries.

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

fn operation_strategy() -> impl Strategy<Value = Operation> {
    prop_oneof![
        Just(Operation::AcceptData),
        Just(Operation::SendData),
        Just(Operation::QueryRelay),
        Just(Operation::CompletenessAuthority),
        Just(Operation::CrossTenantAccess),
    ]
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

fn policy_strategy(
    class_strat: impl Strategy<Value = PeerClass>,
) -> impl Strategy<Value = PeerPolicy> {
    (
        class_strat,
        operations_set_strategy(),
        any::<bool>(),
        any::<u64>(),
        prop::option::of(0_u64..=1_000_000),
        prop::option::of(0_u64..=1_000_000),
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

const fn opposite(direction: Direction) -> Direction {
    match direction {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

proptest! {
    #[test]
    fn wrong_direction_always_precedes_all_other_checks(
        policy in prop::option::of(policy_strategy(peer_class_strategy())),
        op in operation_strategy(),
        gate in gate_strategy(),
        now in 0_u64..=1_500_000,
    ) {
        let decision = decide(policy.as_ref(), op, opposite(op.direction()), &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn unknown_or_out_of_window_policy_always_denies_as_unknown_peer(
        policy in prop::option::of(policy_strategy(peer_class_strategy())),
        op in operation_strategy(),
        gate in gate_strategy(),
        now in 0_u64..=1_500_000,
    ) {
        let is_effective = policy
            .as_ref()
            .is_some_and(|p| p.in_force_at(now) && p.class != PeerClass::Unknown);
        if !is_effective {
            let decision = decide(policy.as_ref(), op, op.direction(), &gate, now);
            prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer));
        }
    }

    #[test]
    fn accept_data_never_bypasses_gate_and_enforces_precedence(
        class in non_unknown_class_strategy(),
        operations in operations_set_strategy(),
        relay_granted in any::<bool>(),
        gate in gate_strategy(),
        now in 100_u64..=500_000,
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-accept".to_owned(),
            class,
            operations: operations.clone(),
            relay_granted,
            scope: "scope-a".to_owned(),
            policy_version: 1,
            valid_from: Some(0),
            expires_at: Some(now.saturating_add(100)),
        };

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
    fn send_data_ignores_gate_and_enforces_class_and_config(
        class in non_unknown_class_strategy(),
        operations in operations_set_strategy(),
        relay_granted in any::<bool>(),
        gate_a in gate_strategy(),
        gate_b in gate_strategy(),
        now in 100_u64..=500_000,
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-send".to_owned(),
            class,
            operations: operations.clone(),
            relay_granted,
            scope: "scope-b".to_owned(),
            policy_version: 2,
            valid_from: None,
            expires_at: None,
        };

        let dec_a = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate_a, now);
        let dec_b = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate_b, now);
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
    fn relay_and_never_granted_operations_obey_strict_class_matrix(
        class in non_unknown_class_strategy(),
        operations in operations_set_strategy(),
        relay_granted in any::<bool>(),
        gate in gate_strategy(),
        now in 0_u64..=500_000,
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-relay".to_owned(),
            class,
            operations,
            relay_granted,
            scope: "scope-c".to_owned(),
            policy_version: 3,
            valid_from: None,
            expires_at: None,
        };

        let relay_dec = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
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
                now
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::CrossTenantAccess,
                Direction::Inbound,
                &gate,
                now
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
    }

    #[test]
    fn gate_evidence_counts_and_decision_accessors_are_consistent(
        policy in prop::option::of(policy_strategy(peer_class_strategy())),
        op in operation_strategy(),
        gate in gate_strategy(),
        now in 0_u64..=1_500_000,
    ) {
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);

        let decision = decide(policy.as_ref(), op, op.direction(), &gate, now);
        prop_assert_eq!(decision.is_allowed(), decision.deny_reason().is_none());
    }
}

#[test]
fn validity_window_half_open_boundaries_and_labels() {
    let base = PeerPolicy {
        peer_id: "peer-window".to_owned(),
        class: PeerClass::FullyTrusted,
        operations: [Operation::AcceptData, Operation::SendData]
            .into_iter()
            .collect(),
        relay_granted: true,
        scope: "scope-w".to_owned(),
        policy_version: 1,
        valid_from: Some(100),
        expires_at: Some(200),
    };
    assert!(!base.in_force_at(99));
    assert!(base.in_force_at(100));
    assert!(base.in_force_at(199));
    assert!(!base.in_force_at(200));

    let max_start = PeerPolicy {
        valid_from: Some(u64::MAX),
        expires_at: None,
        ..base.clone()
    };
    assert!(max_start.in_force_at(u64::MAX));
    assert!(!max_start.in_force_at(u64::MAX - 1));

    let zero_expiry = PeerPolicy {
        valid_from: None,
        expires_at: Some(0),
        ..base
    };
    assert!(!zero_expiry.in_force_at(0));

    assert_eq!(GateEvidence::all_pass().failed_count(), 0);
    assert!(GateEvidence::all_pass().passed());
    assert_eq!(GateEvidence::default().failed_count(), 4);
    assert!(!GateEvidence::default().passed());

    for label in [
        PeerClass::FullyTrusted.as_str(),
        PeerClass::SendOnly.as_str(),
        PeerClass::AcceptSignedFrom.as_str(),
        PeerClass::Unknown.as_str(),
        Operation::AcceptData.as_str(),
        Operation::SendData.as_str(),
        Operation::QueryRelay.as_str(),
        Operation::CompletenessAuthority.as_str(),
        Operation::CrossTenantAccess.as_str(),
        DenyReason::UnknownPeer.as_str(),
        DenyReason::NotConfigured.as_str(),
        DenyReason::ClassForbids.as_str(),
        DenyReason::GateNotPassed.as_str(),
        DenyReason::NotGrantedByClass.as_str(),
        DenyReason::WrongDirection.as_str(),
    ] {
        assert!(!label.is_empty());
        assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
    }
}
