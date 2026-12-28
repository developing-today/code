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
        peer_id: "peer-1".to_owned(),
        class,
        operations,
        relay_granted,
        scope: "scope-1".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    /// Evaluating any operation in the wrong direction always returns
    /// `WrongDirection`, regardless of policy state or gate evidence.
    #[test]
    fn prop_wrong_direction_always_precedes_other_checks(
        has_policy in any::<bool>(),
        class in peer_class_strategy(),
        ops in operations_set_strategy(),
        relay_granted in any::<bool>(),
        op in operation_strategy(),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, ops, relay_granted, None, None);
        let policy_opt = if has_policy { Some(&policy) } else { None };
        let decision = decide(policy_opt, op, opposite(op.direction()), &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
    }

    /// Missing policy, `PeerClass::Unknown`, or a policy outside its validity
    /// window `[valid_from, expires_at)` always yields `UnknownPeer`.
    #[test]
    fn prop_unknown_or_inactive_policy_always_denies_as_unknown_peer(
        class in peer_class_strategy(),
        ops in operations_set_strategy(),
        relay_granted in any::<bool>(),
        op in operation_strategy(),
        gate in gate_strategy(),
        valid_from in 10_u64..1_000,
        window in 0_u64..500,
    ) {
        let dir = op.direction();
        prop_assert_eq!(
            decide(None, op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        let unknown_policy = make_policy(PeerClass::Unknown, ops.clone(), relay_granted, None, None);
        prop_assert_eq!(
            decide(Some(&unknown_policy), op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        let expires_at = valid_from + window;
        let bounded = make_policy(class, ops, relay_granted, Some(valid_from), Some(expires_at));
        prop_assert!(!bounded.in_force_at(valid_from - 1));
        prop_assert!(!bounded.in_force_at(expires_at));
        prop_assert_eq!(
            decide(Some(&bounded), op, dir, &gate, valid_from - 1),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&bounded), op, dir, &gate, expires_at),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    /// `CompletenessAuthority` and `CrossTenantAccess` are never granted by any
    /// peer class, even for `FullyTrusted` with all operations and relay enabled.
    #[test]
    fn prop_completeness_and_cross_tenant_never_granted_by_class(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        ops in operations_set_strategy(),
        relay_granted in any::<bool>(),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, ops, relay_granted, None, None);
        prop_assert_eq!(
            decide(Some(&policy), Operation::CompletenessAuthority, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
        prop_assert_eq!(
            decide(Some(&policy), Operation::CrossTenantAccess, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
    }

    /// Inbound `AcceptData` strictly enforces class -> configured -> gate, and
    /// never waives any of the four gate predicates even for `FullyTrusted`.
    #[test]
    fn prop_accept_data_enforces_class_config_and_full_gate(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        ops in operations_set_strategy(),
        relay_granted in any::<bool>(),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        prop_assert!(gate.failed_count() <= 4);

        let policy = make_policy(class, ops.clone(), relay_granted, None, None);
        let got = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);

        let expected = match class {
            PeerClass::SendOnly | PeerClass::Unknown => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                if !ops.contains(&Operation::AcceptData) {
                    Decision::Deny(DenyReason::NotConfigured)
                } else if !gate.passed() {
                    Decision::Deny(DenyReason::GateNotPassed)
                } else {
                    Decision::Allow
                }
            }
        };
        prop_assert_eq!(got, expected);
    }

    /// Outbound `SendData` and `QueryRelay` follow the exact directional class
    /// matrix and are independent of inbound `GateEvidence`.
    #[test]
    fn prop_send_data_and_query_relay_matrix(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        ops in operations_set_strategy(),
        relay_granted in any::<bool>(),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, ops.clone(), relay_granted, None, None);

        let send_got = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, now);
        let send_expected = match class {
            PeerClass::AcceptSignedFrom | PeerClass::Unknown => {
                Decision::Deny(DenyReason::ClassForbids)
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if ops.contains(&Operation::SendData) {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotConfigured)
                }
            }
        };
        prop_assert_eq!(send_got, send_expected);

        let relay_got = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
        let relay_expected = match class {
            PeerClass::AcceptSignedFrom | PeerClass::Unknown => {
                Decision::Deny(DenyReason::ClassForbids)
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if relay_granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotGrantedByClass)
                }
            }
        };
        prop_assert_eq!(relay_got, relay_expected);
    }
}
