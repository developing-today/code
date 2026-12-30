//! Property-based tests for [`id_sync::federation::slices::b31_peer_classes`].
//!
//! Covers exhaustive [`PeerClass`] x [`Operation`] x [`Direction`] x
//! [`GateEvidence`] matrix invariants, [`PeerPolicy::in_force_at`] window
//! boundaries, [`GateEvidence::failed_count`] conservation, and
//! [`Decision`]/[`DenyReason`] semantics.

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

fn arb_direction() -> impl Strategy<Value = Direction> {
    prop_oneof![Just(Direction::Inbound), Just(Direction::Outbound)]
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn decision_matrix_enforces_direction_window_class_and_gate_invariants(
        class in arb_class(),
        op in arb_operation(),
        dir in arb_direction(),
        gate in arb_gate(),
        allow_accept in any::<bool>(),
        allow_send in any::<bool>(),
        relay_granted in any::<bool>(),
        now in 50_u64..=500_u64,
        valid_from in prop::option::of(0_u64..=600_u64),
        expires_at in prop::option::of(0_u64..=600_u64),
    ) {
        // GateEvidence::passed() <-> failed_count() == 0, and failed_count() <= 4.
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);

        let mut operations = BTreeSet::new();
        if allow_accept {
            operations.insert(Operation::AcceptData);
        }
        if allow_send {
            operations.insert(Operation::SendData);
        }
        let policy = PeerPolicy {
            peer_id: "peer-1".to_owned(),
            class,
            operations,
            relay_granted,
            scope: "scope-1".to_owned(),
            policy_version: 1,
            valid_from,
            expires_at,
        };

        let expected_in_force = valid_from.is_none_or(|from| now >= from)
            && expires_at.is_none_or(|until| now < until);
        prop_assert_eq!(policy.in_force_at(now), expected_in_force);

        let decision = decide(Some(&policy), op, dir, &gate, now);
        prop_assert_eq!(decision.is_allowed(), decision == Decision::Allow);
        prop_assert_eq!(decision.deny_reason().is_none(), decision.is_allowed());

        // 1. Direction mismatch always denies with WrongDirection first.
        if dir != op.direction() {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
            return Ok(());
        }

        // 2. Out-of-window policy or Unknown class always denies with UnknownPeer.
        if !expected_in_force || class == PeerClass::Unknown {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer));
            return Ok(());
        }

        // 3. No peer class ever grants CompletenessAuthority or CrossTenantAccess.
        if matches!(
            op,
            Operation::CompletenessAuthority | Operation::CrossTenantAccess
        ) {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::NotGrantedByClass));
            return Ok(());
        }

        // 4. Operation-specific invariants.
        match op {
            Operation::AcceptData => match class {
                PeerClass::SendOnly => {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::ClassForbids));
                }
                PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                    if !allow_accept {
                        prop_assert_eq!(decision, Decision::Deny(DenyReason::NotConfigured));
                    } else if !gate.passed() {
                        // Even FullyTrusted never waives the universal gate.
                        prop_assert_eq!(decision, Decision::Deny(DenyReason::GateNotPassed));
                    } else {
                        prop_assert_eq!(decision, Decision::Allow);
                    }
                }
                PeerClass::Unknown => prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer)),
            },
            Operation::SendData => match class {
                PeerClass::AcceptSignedFrom => {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::ClassForbids));
                }
                PeerClass::FullyTrusted | PeerClass::SendOnly => {
                    if allow_send {
                        prop_assert_eq!(decision, Decision::Allow);
                    } else {
                        prop_assert_eq!(decision, Decision::Deny(DenyReason::NotConfigured));
                    }
                }
                PeerClass::Unknown => prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer)),
            },
            Operation::QueryRelay => match class {
                PeerClass::AcceptSignedFrom => {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::ClassForbids));
                }
                PeerClass::FullyTrusted | PeerClass::SendOnly => {
                    if relay_granted {
                        prop_assert_eq!(decision, Decision::Allow);
                    } else {
                        prop_assert_eq!(decision, Decision::Deny(DenyReason::NotGrantedByClass));
                    }
                }
                PeerClass::Unknown => prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer)),
            },
            Operation::CompletenessAuthority | Operation::CrossTenantAccess => prop_assert_eq!(decision, Decision::Deny(DenyReason::NotGrantedByClass)),
        }
    }

    #[test]
    fn missing_policy_always_denies_with_wrong_direction_or_unknown_peer(
        op in arb_operation(),
        dir in arb_direction(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let decision = decide(None, op, dir, &gate, now);
        if dir != op.direction() {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        } else {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer));
        }
    }
}
