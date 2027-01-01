//! Property-based tests for `id_sync::federation::slices::b31_peer_classes`.
//!
//! Covers the directional peer-class policy matrix: direction mismatch
//! precedence, unknown-peer and validity-window defaults, `AcceptData`
//! class/config/gate requirements (including non-bypass for `FullyTrusted`),
//! `SendData` gate independence, and non-class-granted operations
//! (`QueryRelay`, `CompletenessAuthority`, `CrossTenantAccess`).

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

fn arb_non_unknown_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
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

fn arb_operations_set() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(arb_operation(), 0..=5)
}

fn make_policy(
    class: PeerClass,
    operations: BTreeSet<Operation>,
    relay_granted: bool,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: String::from("peer-prop"),
        class,
        operations,
        relay_granted,
        scope: String::from("scope-prop"),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

const fn flip_direction(dir: Direction) -> Direction {
    match dir {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn wrong_direction_always_precedes_other_denials(
        has_policy in any::<bool>(),
        class in arb_peer_class(),
        ops in arb_operations_set(),
        relay_granted in any::<bool>(),
        op in arb_operation(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, ops, relay_granted, None, None);
        let opt_policy = if has_policy { Some(&policy) } else { None };
        let wrong_dir = flip_direction(op.direction());
        prop_assert_eq!(
            decide(opt_policy, op, wrong_dir, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );
    }

    #[test]
    fn unknown_peer_none_explicit_or_outside_validity_window_always_denied(
        class in arb_non_unknown_class(),
        ops in arb_operations_set(),
        relay_granted in any::<bool>(),
        op in arb_operation(),
        gate in arb_gate(),
        valid_from in 10u64..100_000u64,
        span in 1u64..10_000u64,
    ) {
        let expires_at = valid_from.saturating_add(span);
        let dir = op.direction();

        // Missing policy -> UnknownPeer.
        prop_assert_eq!(
            decide(None, op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Explicit PeerClass::Unknown -> UnknownPeer even while in-force.
        let unknown_policy = make_policy(
            PeerClass::Unknown,
            ops.clone(),
            relay_granted,
            Some(valid_from),
            Some(expires_at),
        );
        prop_assert!(unknown_policy.in_force_at(valid_from));
        prop_assert_eq!(
            decide(Some(&unknown_policy), op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Outside [valid_from, expires_at) -> UnknownPeer.
        let bounded = make_policy(
            class,
            ops,
            relay_granted,
            Some(valid_from),
            Some(expires_at),
        );
        prop_assert!(!bounded.in_force_at(valid_from - 1));
        prop_assert!(bounded.in_force_at(valid_from));
        prop_assert!(bounded.in_force_at(expires_at - 1));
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

    #[test]
    fn accept_data_enforces_class_configuration_and_full_gate(
        class in arb_non_unknown_class(),
        ops in arb_operations_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, ops.clone(), relay_granted, None, None);
        let verdict = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);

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
        prop_assert_eq!(verdict, expected);
    }

    #[test]
    fn send_data_enforces_class_and_configuration_independently_of_gate(
        class in arb_non_unknown_class(),
        ops in arb_operations_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, ops.clone(), relay_granted, None, None);
        let verdict = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, now);
        let verdict_all_pass = decide(
            Some(&policy),
            Operation::SendData,
            Direction::Outbound,
            &GateEvidence::all_pass(),
            now,
        );
        prop_assert_eq!(verdict, verdict_all_pass);

        let expected = match class {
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
        prop_assert_eq!(verdict, expected);
    }

    #[test]
    fn relay_completeness_and_cross_tenant_are_never_granted_by_class_alone(
        class in arb_non_unknown_class(),
        ops in arb_operations_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, ops, relay_granted, None, None);

        let relay_verdict = decide(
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
        prop_assert_eq!(relay_verdict, expected_relay);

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
}
