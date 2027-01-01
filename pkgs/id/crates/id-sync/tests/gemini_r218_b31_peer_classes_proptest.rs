//! Property-based integration tests for `id_sync::federation::slices::b31_peer_classes`
//! (Refs #10186).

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

fn ops_set_strategy() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(operation_strategy(), 0..=5)
}

fn policy_strategy() -> impl Strategy<Value = PeerPolicy> {
    (
        peer_class_strategy(),
        ops_set_strategy(),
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
                    scope: "scope-main".to_owned(),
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
    #[test]
    fn wrong_direction_always_denies_with_wrong_direction(
        policy in prop::option::of(policy_strategy()),
        op in operation_strategy(),
        gate in gate_strategy(),
        now in 0_u64..2_000,
    ) {
        let verdict = decide(policy.as_ref(), op, opposite(op.direction()), &gate, now);
        prop_assert_eq!(verdict, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!verdict.is_allowed());
        prop_assert_eq!(verdict.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn missing_unknown_or_out_of_window_policy_denies_as_unknown_peer(
        mut policy in policy_strategy(),
        op in operation_strategy(),
        gate in gate_strategy(),
        now in 0_u64..2_000,
    ) {
        // No policy at all always denies as UnknownPeer.
        let none_verdict = decide(None, op, op.direction(), &gate, now);
        prop_assert_eq!(none_verdict, Decision::Deny(DenyReason::UnknownPeer));

        // Explicit PeerClass::Unknown denies as UnknownPeer.
        policy.class = PeerClass::Unknown;
        let unknown_verdict = decide(Some(&policy), op, op.direction(), &gate, now);
        prop_assert_eq!(unknown_verdict, Decision::Deny(DenyReason::UnknownPeer));

        // Out-of-window policy denies as UnknownPeer even if FullyTrusted.
        policy.class = PeerClass::FullyTrusted;
        if !policy.in_force_at(now) {
            let expired_verdict = decide(Some(&policy), op, op.direction(), &gate, now);
            prop_assert_eq!(expired_verdict, Decision::Deny(DenyReason::UnknownPeer));
        }
    }

    #[test]
    fn inbound_accept_never_waives_gate_for_any_class(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        has_accept in any::<bool>(),
        gate in gate_strategy(),
        now in 100_u64..500,
    ) {
        let mut operations = BTreeSet::new();
        if has_accept {
            operations.insert(Operation::AcceptData);
        }
        let policy = PeerPolicy {
            peer_id: "peer-accept".to_owned(),
            class,
            operations,
            relay_granted: true,
            scope: "scope-a".to_owned(),
            policy_version: 1,
            valid_from: Some(50),
            expires_at: Some(1_000),
        };

        let verdict = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);

        match class {
            PeerClass::SendOnly => {
                prop_assert_eq!(verdict, Decision::Deny(DenyReason::ClassForbids));
            }
            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                if !has_accept {
                    prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotConfigured));
                } else if !gate.passed() {
                    prop_assert_eq!(verdict, Decision::Deny(DenyReason::GateNotPassed));
                } else {
                    prop_assert_eq!(verdict, Decision::Allow);
                }
            }
            PeerClass::Unknown => {
                prop_assert_eq!(verdict, Decision::Deny(DenyReason::UnknownPeer));
            }
        }
    }

    #[test]
    fn outbound_send_and_relay_respect_class_and_explicit_grant(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        has_send in any::<bool>(),
        relay_granted in any::<bool>(),
        gate in gate_strategy(),
        now in 100_u64..500,
    ) {
        let mut operations = BTreeSet::new();
        if has_send {
            operations.insert(Operation::SendData);
        }
        let policy = PeerPolicy {
            peer_id: "peer-out".to_owned(),
            class,
            operations,
            relay_granted,
            scope: "scope-b".to_owned(),
            policy_version: 2,
            valid_from: Some(0),
            expires_at: Some(1_000),
        };

        let send_verdict = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, now);
        let relay_verdict = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);

        match class {
            PeerClass::AcceptSignedFrom => {
                prop_assert_eq!(send_verdict, Decision::Deny(DenyReason::ClassForbids));
                prop_assert_eq!(relay_verdict, Decision::Deny(DenyReason::ClassForbids));
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                let expected_send = if has_send {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotConfigured)
                };
                prop_assert_eq!(send_verdict, expected_send);

                let expected_relay = if relay_granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotGrantedByClass)
                };
                prop_assert_eq!(relay_verdict, expected_relay);
            }
            PeerClass::Unknown => {
                prop_assert_eq!(send_verdict, Decision::Deny(DenyReason::UnknownPeer));
                prop_assert_eq!(relay_verdict, Decision::Deny(DenyReason::UnknownPeer));
            }
        }
    }

    #[test]
    fn completeness_and_cross_tenant_are_never_granted_by_any_class(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        op in prop_oneof![
            Just(Operation::CompletenessAuthority),
            Just(Operation::CrossTenantAccess),
        ],
        now in 100_u64..500,
    ) {
        let mut operations = BTreeSet::new();
        operations.insert(Operation::AcceptData);
        operations.insert(Operation::SendData);
        operations.insert(Operation::QueryRelay);
        operations.insert(Operation::CompletenessAuthority);
        operations.insert(Operation::CrossTenantAccess);
        let policy = PeerPolicy {
            peer_id: "peer-privileged".to_owned(),
            class,
            operations,
            relay_granted: true,
            scope: "scope-c".to_owned(),
            policy_version: 3,
            valid_from: None,
            expires_at: None,
        };

        let verdict = decide(Some(&policy), op, op.direction(), &GateEvidence::all_pass(), now);
        prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotGrantedByClass));
    }

    #[test]
    fn decision_helpers_and_labels_are_consistent(
        policy in prop::option::of(policy_strategy()),
        op in operation_strategy(),
        dir in prop_oneof![Just(Direction::Inbound), Just(Direction::Outbound)],
        gate in gate_strategy(),
        now in 0_u64..2_000,
    ) {
        let verdict = decide(policy.as_ref(), op, dir, &gate, now);
        prop_assert_eq!(verdict.is_allowed(), verdict.deny_reason().is_none());
        prop_assert!(!op.as_str().is_empty());
        if let Some(reason) = verdict.deny_reason() {
            let label = reason.as_str();
            prop_assert!(!label.is_empty());
            prop_assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        }
        if let Some(p) = &policy {
            let clabel = p.class.as_str();
            prop_assert!(!clabel.is_empty());
            prop_assert!(clabel.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        }
    }
}
