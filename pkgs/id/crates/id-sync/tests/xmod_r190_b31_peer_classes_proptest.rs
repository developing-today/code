//! Property-based tests for `id_sync::federation::slices::b31_peer_classes` (Refs #10186, #9110).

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
        prop::collection::btree_set(arb_operation(), 0..5),
        any::<bool>(),
        1u64..100,
        prop::option::of(10u64..500),
        prop::option::of(10u64..500),
    )
        .prop_map(
            |(class, operations, relay_granted, policy_version, valid_from, expires_at)| {
                PeerPolicy {
                    peer_id: "peer-prop".to_owned(),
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

const fn flip_dir(d: Direction) -> Direction {
    match d {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

proptest! {
    #[test]
    fn wrong_direction_always_denied_before_policy_or_gate(
        policy in prop::option::of(arb_policy()),
        op in arb_operation(),
        gate in arb_gate(),
        now in 0u64..1_000,
    ) {
        let wrong = flip_dir(op.direction());
        let decision = decide(policy.as_ref(), op, wrong, &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn unknown_or_out_of_window_policy_always_denies_as_unknown_peer(
        mut policy in arb_policy(),
        op in arb_operation(),
        gate in arb_gate(),
        start in 50u64..300,
        span in 1u64..200,
    ) {
        let dir = op.direction();
        // Absent policy is always UnknownPeer.
        prop_assert_eq!(
            decide(None, op, dir, &gate, start),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Explicit PeerClass::Unknown inside validity window is UnknownPeer.
        policy.class = PeerClass::Unknown;
        policy.valid_from = Some(start);
        policy.expires_at = Some(start + span);
        prop_assert_eq!(
            decide(Some(&policy), op, dir, &gate, start),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Even FullyTrusted outside [valid_from, expires_at) is UnknownPeer.
        policy.class = PeerClass::FullyTrusted;
        prop_assert!(!policy.in_force_at(start - 1));
        prop_assert!(policy.in_force_at(start));
        prop_assert!(!policy.in_force_at(start + span));
        prop_assert_eq!(
            decide(Some(&policy), op, dir, &gate, start - 1),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&policy), op, dir, &gate, start + span),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn inbound_accept_enforces_class_config_and_full_gate_without_bypass(
        class in arb_class(),
        has_accept in any::<bool>(),
        gate in arb_gate(),
        now in 0u64..1_000,
    ) {
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        prop_assert!(gate.failed_count() <= 4);

        let mut operations = BTreeSet::new();
        if has_accept {
            operations.insert(Operation::AcceptData);
        }
        let policy = PeerPolicy {
            peer_id: "peer-accept".to_owned(),
            class,
            operations,
            relay_granted: true,
            scope: "default".to_owned(),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };

        let decision = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
        match class {
            PeerClass::Unknown => prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer)),
            PeerClass::SendOnly => prop_assert_eq!(decision, Decision::Deny(DenyReason::ClassForbids)),
            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                if !has_accept {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::NotConfigured));
                } else if !gate.passed() {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::GateNotPassed));
                } else {
                    prop_assert_eq!(decision, Decision::Allow);
                }
            }
        }
    }

    #[test]
    fn outbound_send_and_relay_enforce_class_precedence_and_never_grant_authority(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        has_send in any::<bool>(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in 0u64..1_000,
    ) {
        let mut operations = BTreeSet::new();
        if has_send {
            operations.insert(Operation::SendData);
        }
        operations.insert(Operation::QueryRelay);
        operations.insert(Operation::CompletenessAuthority);
        operations.insert(Operation::CrossTenantAccess);

        let policy = PeerPolicy {
            peer_id: "peer-out".to_owned(),
            class,
            operations,
            relay_granted,
            scope: "default".to_owned(),
            policy_version: 2,
            valid_from: None,
            expires_at: None,
        };

        // SendData ignores GateEvidence.
        let send_dec = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, now);
        match class {
            PeerClass::AcceptSignedFrom => prop_assert_eq!(send_dec, Decision::Deny(DenyReason::ClassForbids)),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                let expected = if has_send {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotConfigured)
                };
                prop_assert_eq!(send_dec, expected);
            }
            PeerClass::Unknown => unreachable!(),
        }

        // QueryRelay: class gate precedes relay_granted.
        let relay_dec = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
        match class {
            PeerClass::AcceptSignedFrom => prop_assert_eq!(relay_dec, Decision::Deny(DenyReason::ClassForbids)),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                let expected = if relay_granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotGrantedByClass)
                };
                prop_assert_eq!(relay_dec, expected);
            }
            PeerClass::Unknown => unreachable!(),
        }

        // CompletenessAuthority and CrossTenantAccess are never granted by any class.
        prop_assert_eq!(
            decide(Some(&policy), Operation::CompletenessAuthority, Direction::Inbound, &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
        prop_assert_eq!(
            decide(Some(&policy), Operation::CrossTenantAccess, Direction::Inbound, &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
    }

    #[test]
    fn decision_helpers_consistent_with_variants(
        policy in prop::option::of(arb_policy()),
        op in arb_operation(),
        gate in arb_gate(),
        now in 0u64..1_000,
    ) {
        let decision = decide(policy.as_ref(), op, op.direction(), &gate, now);
        prop_assert_eq!(decision.is_allowed(), decision.deny_reason().is_none());
        if let Some(reason) = decision.deny_reason() {
            prop_assert!(!reason.as_str().is_empty());
        }
    }
}
