//! Property-based tests for `id_sync::federation::slices::b31_peer_classes`.
//!
//! Covers the directional peer-class policy matrix: unknown-peer restrictive
//! default, validity-window boundaries, wrong-direction rejection, universal
//! gate non-waiver for `FullyTrusted` and `AcceptSignedFrom`, explicit
//! operation configuration, separate `relay_granted` semantics, and
//! non-grantable `CompletenessAuthority`/`CrossTenantAccess` invariants.
//!
//! Refs #10186.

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

fn make_policy(
    class: PeerClass,
    ops: &[Operation],
    relay_granted: bool,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: String::from("peer-test"),
        class,
        operations: ops.iter().copied().collect::<BTreeSet<_>>(),
        relay_granted,
        scope: String::from("scope/main"),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #[test]
    fn wrong_direction_always_precedes_policy_and_gate(
        class in arb_class(),
        op in arb_operation(),
        gate in arb_gate(),
        relay_granted in any::<bool>(),
        now in any::<u64>(),
    ) {
        let wrong_dir = match op.direction() {
            Direction::Inbound => Direction::Outbound,
            Direction::Outbound => Direction::Inbound,
        };
        let policy = make_policy(
            class,
            &[Operation::AcceptData, Operation::SendData, Operation::QueryRelay],
            relay_granted,
            None,
            None,
        );
        prop_assert_eq!(
            decide(Some(&policy), op, wrong_dir, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );
        prop_assert_eq!(
            decide(None, op, wrong_dir, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );
    }

    #[test]
    fn unknown_peer_and_out_of_window_policy_always_deny(
        class in arb_class(),
        op in arb_operation(),
        gate in arb_gate(),
        relay_granted in any::<bool>(),
        valid_from in 10_u64..=5_000,
        span in 1_u64..=2_000,
    ) {
        let expires_at = valid_from.saturating_add(span);
        let dir = op.direction();

        // Missing policy -> UnknownPeer.
        prop_assert_eq!(
            decide(None, op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Explicit PeerClass::Unknown -> UnknownPeer.
        let unk = make_policy(
            PeerClass::Unknown,
            &[Operation::AcceptData, Operation::SendData],
            true,
            None,
            None,
        );
        prop_assert_eq!(
            decide(Some(&unk), op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Policy before valid_from or at/after expires_at -> UnknownPeer.
        let bounded = make_policy(
            class,
            &[Operation::AcceptData, Operation::SendData],
            relay_granted,
            Some(valid_from),
            Some(expires_at),
        );
        prop_assert!(bounded.in_force_at(valid_from));
        prop_assert!(!bounded.in_force_at(valid_from.saturating_sub(1)));
        prop_assert!(!bounded.in_force_at(expires_at));
        prop_assert_eq!(
            decide(Some(&bounded), op, dir, &gate, valid_from.saturating_sub(1)),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&bounded), op, dir, &gate, expires_at),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn inbound_acceptance_never_waives_gate_and_respects_class_and_config(
        class in arb_class(),
        gate in arb_gate(),
        configured in any::<bool>(),
        now in any::<u64>(),
    ) {
        let expected_failed = usize::from(!gate.signature_valid)
            + usize::from(!gate.signer_authorized)
            + usize::from(!gate.semantically_valid)
            + usize::from(!gate.scope_authorized);
        prop_assert_eq!(gate.failed_count(), expected_failed);
        prop_assert_eq!(gate.passed(), expected_failed == 0);

        let ops: &[Operation] = if configured { &[Operation::AcceptData] } else { &[] };
        let policy = make_policy(class, ops, true, None, None);
        let verdict = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);

        match class {
            PeerClass::Unknown => {
                prop_assert_eq!(verdict, Decision::Deny(DenyReason::UnknownPeer));
            }
            PeerClass::SendOnly => {
                prop_assert_eq!(verdict, Decision::Deny(DenyReason::ClassForbids));
            }
            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                if !configured {
                    prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotConfigured));
                } else if !gate.passed() {
                    prop_assert_eq!(verdict, Decision::Deny(DenyReason::GateNotPassed));
                } else {
                    prop_assert_eq!(verdict, Decision::Allow);
                }
            }
        }
        prop_assert_eq!(verdict.is_allowed(), verdict == Decision::Allow);
        prop_assert_eq!(verdict.deny_reason().is_none(), verdict.is_allowed());
    }

    #[test]
    fn outbound_send_query_relay_and_non_grantable_operations(
        class in arb_class(),
        gate in arb_gate(),
        send_configured in any::<bool>(),
        relay_granted in any::<bool>(),
        now in any::<u64>(),
    ) {
        let ops: &[Operation] = if send_configured {
            &[Operation::SendData, Operation::QueryRelay, Operation::CompletenessAuthority, Operation::CrossTenantAccess]
        } else {
            &[Operation::QueryRelay, Operation::CompletenessAuthority, Operation::CrossTenantAccess]
        };
        let policy = make_policy(class, ops, relay_granted, None, None);

        // SendData depends on class + SendData configuration, never on gate evidence.
        let send_verdict = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, now);
        match class {
            PeerClass::Unknown => prop_assert_eq!(send_verdict, Decision::Deny(DenyReason::UnknownPeer)),
            PeerClass::AcceptSignedFrom => prop_assert_eq!(send_verdict, Decision::Deny(DenyReason::ClassForbids)),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if send_configured {
                    prop_assert_eq!(send_verdict, Decision::Allow);
                } else {
                    prop_assert_eq!(send_verdict, Decision::Deny(DenyReason::NotConfigured));
                }
            }
        }

        // QueryRelay requires outbound-capable class AND explicit relay_granted.
        let relay_verdict = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
        match class {
            PeerClass::Unknown => prop_assert_eq!(relay_verdict, Decision::Deny(DenyReason::UnknownPeer)),
            PeerClass::AcceptSignedFrom => prop_assert_eq!(relay_verdict, Decision::Deny(DenyReason::ClassForbids)),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if relay_granted {
                    prop_assert_eq!(relay_verdict, Decision::Allow);
                } else {
                    prop_assert_eq!(relay_verdict, Decision::Deny(DenyReason::NotGrantedByClass));
                }
            }
        }

        // CompletenessAuthority and CrossTenantAccess are never granted by any class.
        let expected_non_grantable = if class == PeerClass::Unknown {
            Decision::Deny(DenyReason::UnknownPeer)
        } else {
            Decision::Deny(DenyReason::NotGrantedByClass)
        };
        prop_assert_eq!(
            decide(Some(&policy), Operation::CompletenessAuthority, Direction::Inbound, &gate, now),
            expected_non_grantable
        );
        prop_assert_eq!(
            decide(Some(&policy), Operation::CrossTenantAccess, Direction::Inbound, &gate, now),
            expected_non_grantable
        );

        // Stable label smoke checks.
        prop_assert!(!class.as_str().is_empty());
        prop_assert_eq!(DenyReason::GateNotPassed.as_str(), "gate_not_passed");
        prop_assert_eq!(Operation::QueryRelay.as_str(), "query_relay");
    }
}
