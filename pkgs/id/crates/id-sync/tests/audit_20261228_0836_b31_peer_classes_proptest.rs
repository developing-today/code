//! Property-based tests for `id_sync::federation::slices::b31_peer_classes`
//! (Crate Audit 1A, 2026-12-28 08:36 UTC; Refs #4406, Refs #25105).

use std::collections::BTreeSet;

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

fn arb_ops_set() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(arb_operation(), 0..=5)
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
        scope: "scope:default".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #[test]
    fn wrong_direction_precedes_all_other_policy_checks(
        has_policy in any::<bool>(),
        class in arb_class(),
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        op in arb_operation(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, ops, relay_granted, None, None);
        let policy_ref = has_policy.then_some(&policy);
        let verdict = decide(policy_ref, op, opposite(op.direction()), &gate, now);
        prop_assert_eq!(verdict, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!verdict.is_allowed());
        prop_assert_eq!(verdict.deny_reason(), Some(DenyReason::WrongDirection));
        prop_assert_eq!(DenyReason::WrongDirection.as_str(), "wrong_direction");
    }

    #[test]
    fn unknown_and_out_of_window_policies_always_deny_as_unknown_peer(
        class in arb_non_unknown_class(),
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        op in arb_operation(),
        gate in arb_gate(),
        from in 10u64..100_000,
        span in 1u64..10_000,
    ) {
        let until = from.saturating_add(span);
        let dir = op.direction();

        // Missing policy -> UnknownPeer.
        prop_assert_eq!(
            decide(None, op, dir, &gate, from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Explicit PeerClass::Unknown -> UnknownPeer even when in force.
        let explicit_unknown = make_policy(PeerClass::Unknown, ops.clone(), relay_granted, Some(from), Some(until));
        prop_assert!(explicit_unknown.in_force_at(from));
        prop_assert_eq!(
            decide(Some(&explicit_unknown), op, dir, &gate, from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Policy before valid_from or at/after expires_at -> UnknownPeer.
        let bounded = make_policy(class, ops, relay_granted, Some(from), Some(until));
        prop_assert!(!bounded.in_force_at(from.saturating_sub(1)));
        prop_assert!(!bounded.in_force_at(until));
        prop_assert_eq!(
            decide(Some(&bounded), op, dir, &gate, from.saturating_sub(1)),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&bounded), op, dir, &gate, until),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn accept_and_send_directional_matrix_never_waives_gate(
        class in arb_non_unknown_class(),
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in 100u64..10_000,
    ) {
        let policy = make_policy(class, ops.clone(), relay_granted, Some(0), Some(u64::MAX));

        // GateEvidence consistency invariant.
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        prop_assert!(gate.failed_count() <= 4);

        // Inbound AcceptData.
        let accept = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
        match class {
            PeerClass::SendOnly => {
                prop_assert_eq!(accept, Decision::Deny(DenyReason::ClassForbids));
            }
            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                if !ops.contains(&Operation::AcceptData) {
                    prop_assert_eq!(accept, Decision::Deny(DenyReason::NotConfigured));
                } else if !gate.passed() {
                    prop_assert_eq!(accept, Decision::Deny(DenyReason::GateNotPassed));
                } else {
                    prop_assert_eq!(accept, Decision::Allow);
                    prop_assert!(accept.is_allowed());
                    prop_assert_eq!(accept.deny_reason(), None);
                }
            }
            PeerClass::Unknown => {}
        }

        // Outbound SendData ignores gate evidence.
        let send = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, now);
        match class {
            PeerClass::AcceptSignedFrom => {
                prop_assert_eq!(send, Decision::Deny(DenyReason::ClassForbids));
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if ops.contains(&Operation::SendData) {
                    prop_assert_eq!(send, Decision::Allow);
                } else {
                    prop_assert_eq!(send, Decision::Deny(DenyReason::NotConfigured));
                }
            }
            PeerClass::Unknown => {}
        }
    }

    #[test]
    fn relay_requires_explicit_grant_and_completeness_or_cross_tenant_never_allowed(
        class in arb_non_unknown_class(),
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in 100u64..10_000,
    ) {
        let policy = make_policy(class, ops, relay_granted, None, None);

        let relay = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
        match class {
            PeerClass::AcceptSignedFrom => {
                prop_assert_eq!(relay, Decision::Deny(DenyReason::ClassForbids));
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if relay_granted {
                    prop_assert_eq!(relay, Decision::Allow);
                } else {
                    prop_assert_eq!(relay, Decision::Deny(DenyReason::NotGrantedByClass));
                }
            }
            PeerClass::Unknown => {}
        }

        // Neither CompletenessAuthority nor CrossTenantAccess is ever granted by a peer class.
        prop_assert_eq!(
            decide(Some(&policy), Operation::CompletenessAuthority, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
        prop_assert_eq!(
            decide(Some(&policy), Operation::CrossTenantAccess, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
    }
}
