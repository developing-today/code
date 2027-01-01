//! Property-based tests for `id_sync::federation::slices::b31_peer_classes`
//! (Run 127 audit, Refs #10186, #4406).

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
    (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(signature_valid, signer_authorized, semantically_valid, scope_authorized)| GateEvidence {
            signature_valid,
            signer_authorized,
            semantically_valid,
            scope_authorized,
        },
    )
}

fn arb_ops_set() -> impl Strategy<Value = BTreeSet<Operation>> {
    (
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(a, s, q, c, x)| {
            let mut set = BTreeSet::new();
            if a {
                set.insert(Operation::AcceptData);
            }
            if s {
                set.insert(Operation::SendData);
            }
            if q {
                set.insert(Operation::QueryRelay);
            }
            if c {
                set.insert(Operation::CompletenessAuthority);
            }
            if x {
                set.insert(Operation::CrossTenantAccess);
            }
            set
        })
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
    policy_version: u64,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-r127".to_owned(),
        class,
        operations,
        relay_granted,
        scope: "scope-r127".to_owned(),
        policy_version,
        valid_from,
        expires_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn wrong_direction_and_unknown_or_out_of_window_peers_are_always_denied(
        class in arb_peer_class(),
        operations in arb_ops_set(),
        relay_granted in any::<bool>(),
        op in arb_operation(),
        gate in arb_gate(),
        now in any::<u64>(),
        valid_from in proptest::option::of(any::<u64>()),
        expires_at in proptest::option::of(any::<u64>()),
    ) {
        let policy = make_policy(class, operations, relay_granted, 1, valid_from, expires_at);

        let wrong_dir = opposite(op.direction());
        let d_wrong = decide(Some(&policy), op, wrong_dir, &gate, now);
        prop_assert_eq!(d_wrong, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!d_wrong.is_allowed());
        prop_assert_eq!(d_wrong.deny_reason(), Some(DenyReason::WrongDirection));
        prop_assert_eq!(DenyReason::WrongDirection.as_str(), "wrong_direction");

        let d_none = decide(None, op, op.direction(), &gate, now);
        prop_assert_eq!(d_none, Decision::Deny(DenyReason::UnknownPeer));

        let expected_in_force = valid_from.is_none_or(|f| now >= f)
            && expires_at.is_none_or(|u| now < u);
        prop_assert_eq!(policy.in_force_at(now), expected_in_force);

        if !expected_in_force || class == PeerClass::Unknown {
            let d = decide(Some(&policy), op, op.direction(), &gate, now);
            prop_assert_eq!(d, Decision::Deny(DenyReason::UnknownPeer));
            prop_assert!(!d.is_allowed());
        }
    }

    #[test]
    fn inbound_accept_data_never_waives_gate_and_respects_class_and_config(
        class in arb_peer_class(),
        operations in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        policy_version in any::<u64>(),
        now in 100u64..1_000_000u64,
    ) {
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        prop_assert!(gate.failed_count() <= 4);

        let policy = make_policy(
            class,
            operations.clone(),
            relay_granted,
            policy_version,
            Some(now.saturating_sub(50)),
            Some(now.saturating_add(50)),
        );
        let d = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);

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
        prop_assert_eq!(d, expected);
        prop_assert_eq!(d.is_allowed(), matches!(expected, Decision::Allow));
        prop_assert!(!class.as_str().is_empty());
    }

    #[test]
    fn outbound_send_relay_and_never_granted_operations_invariants(
        class in arb_peer_class(),
        operations in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in 100u64..1_000_000u64,
    ) {
        let policy = make_policy(
            class,
            operations.clone(),
            relay_granted,
            7,
            Some(now.saturating_sub(10)),
            Some(now.saturating_add(10)),
        );

        let send_d = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, now);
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
        prop_assert_eq!(send_d, expected_send);

        let relay_d = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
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
        prop_assert_eq!(relay_d, expected_relay);

        for forbidden_op in [Operation::CompletenessAuthority, Operation::CrossTenantAccess] {
            let d = decide(Some(&policy), forbidden_op, Direction::Inbound, &gate, now);
            let expected = if class == PeerClass::Unknown {
                Decision::Deny(DenyReason::UnknownPeer)
            } else {
                Decision::Deny(DenyReason::NotGrantedByClass)
            };
            prop_assert_eq!(d, expected);
            prop_assert!(!forbidden_op.as_str().is_empty());
        }
    }
}
