#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_sync::federation::slices::b31_peer_classes`.
//!
//! Covers directional policy-matrix invariants, validity-window boundaries,
//! fail-closed `UnknownPeer` defaults, non-waivable inbound `GateEvidence`
//! checks, and never-granted operations (`CompletenessAuthority`,
//! `CrossTenantAccess`, and ungranted `QueryRelay`).
//!
//! Refs #4406, #20785.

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

fn arb_direction() -> impl Strategy<Value = Direction> {
    prop_oneof![Just(Direction::Inbound), Just(Direction::Outbound)]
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

fn arb_timestamp() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0u64),
        Just(1u64),
        Just(u64::MAX - 1),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

fn arb_policy() -> impl Strategy<Value = PeerPolicy> {
    (
        "[a-z0-9_-]{1,16}",
        arb_peer_class(),
        arb_operations_set(),
        any::<bool>(),
        "[a-z0-9:/_-]{1,16}",
        any::<u64>(),
        prop::option::of(arb_timestamp()),
        prop::option::of(arb_timestamp()),
    )
        .prop_map(
            |(
                peer_id,
                class,
                operations,
                relay_granted,
                scope,
                policy_version,
                valid_from,
                expires_at,
            )| PeerPolicy {
                peer_id,
                class,
                operations,
                relay_granted,
                scope,
                policy_version,
                valid_from,
                expires_at,
            },
        )
}

proptest! {
    #[test]
    fn prop_wrong_direction_always_precedes_other_denials(
        policy in prop::option::of(arb_policy()),
        operation in arb_operation(),
        gate in arb_gate(),
        now in arb_timestamp(),
    ) {
        let wrong_dir = match operation.direction() {
            Direction::Inbound => Direction::Outbound,
            Direction::Outbound => Direction::Inbound,
        };
        let decision = decide(policy.as_ref(), operation, wrong_dir, &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn prop_unknown_and_out_of_window_policies_fail_closed(
        mut policy in arb_policy(),
        operation in arb_operation(),
        gate in arb_gate(),
        now in arb_timestamp(),
    ) {
        let dir = operation.direction();

        // Missing policy always denies as UnknownPeer.
        let none_dec = decide(None, operation, dir, &gate, now);
        prop_assert_eq!(none_dec, Decision::Deny(DenyReason::UnknownPeer));

        // Explicit PeerClass::Unknown always denies as UnknownPeer.
        policy.class = PeerClass::Unknown;
        let unknown_dec = decide(Some(&policy), operation, dir, &gate, now);
        prop_assert_eq!(unknown_dec, Decision::Deny(DenyReason::UnknownPeer));

        // Out-of-window policy denies as UnknownPeer even when FullyTrusted.
        policy.class = PeerClass::FullyTrusted;
        let expected_in_force = policy.valid_from.is_none_or(|f| now >= f)
            && policy.expires_at.is_none_or(|e| now < e);
        prop_assert_eq!(policy.in_force_at(now), expected_in_force);
        if !expected_in_force {
            let expired_dec = decide(Some(&policy), operation, dir, &gate, now);
            prop_assert_eq!(expired_dec, Decision::Deny(DenyReason::UnknownPeer));
        }
    }

    #[test]
    fn prop_inbound_accept_data_enforces_class_config_and_gate_order(
        mut policy in arb_policy(),
        gate in arb_gate(),
        now in arb_timestamp(),
    ) {
        // GateEvidence helper consistency.
        let expected_passed = gate.signature_valid
            && gate.signer_authorized
            && gate.semantically_valid
            && gate.scope_authorized;
        prop_assert_eq!(gate.passed(), expected_passed);
        prop_assert_eq!(gate.failed_count() == 0, expected_passed);
        prop_assert!(gate.failed_count() <= 4);
        prop_assert!(GateEvidence::all_pass().passed());
        prop_assert_eq!(GateEvidence::all_pass().failed_count(), 0);

        // Force policy into validity window so class/config/gate precedence is exercised.
        policy.valid_from = None;
        policy.expires_at = None;
        let decision = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);

        let expected = match policy.class {
            PeerClass::Unknown => Decision::Deny(DenyReason::UnknownPeer),
            PeerClass::SendOnly => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                if !policy.operations.contains(&Operation::AcceptData) {
                    Decision::Deny(DenyReason::NotConfigured)
                } else if !gate.passed() {
                    Decision::Deny(DenyReason::GateNotPassed)
                } else {
                    Decision::Allow
                }
            }
        };
        prop_assert_eq!(decision, expected);
        prop_assert_eq!(decision.is_allowed(), expected == Decision::Allow);
    }

    #[test]
    fn prop_outbound_send_relay_and_never_granted_operations(
        mut policy in arb_policy(),
        gate in arb_gate(),
        now in arb_timestamp(),
    ) {
        policy.valid_from = None;
        policy.expires_at = None;

        // SendData (Outbound): gate evidence must not block outbound sends.
        let send_dec = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, now);
        let expected_send = match policy.class {
            PeerClass::Unknown => Decision::Deny(DenyReason::UnknownPeer),
            PeerClass::AcceptSignedFrom => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if policy.operations.contains(&Operation::SendData) {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotConfigured)
                }
            }
        };
        prop_assert_eq!(send_dec, expected_send);

        // QueryRelay (Outbound): class gate precedes relay_granted.
        let relay_dec = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
        let expected_relay = match policy.class {
            PeerClass::Unknown => Decision::Deny(DenyReason::UnknownPeer),
            PeerClass::AcceptSignedFrom => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if policy.relay_granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotGrantedByClass)
                }
            }
        };
        prop_assert_eq!(relay_dec, expected_relay);

        // CompletenessAuthority & CrossTenantAccess are never granted by any class.
        for op in [Operation::CompletenessAuthority, Operation::CrossTenantAccess] {
            let dec = decide(Some(&policy), op, Direction::Inbound, &gate, now);
            let expected = if policy.class == PeerClass::Unknown {
                Decision::Deny(DenyReason::UnknownPeer)
            } else {
                Decision::Deny(DenyReason::NotGrantedByClass)
            };
            prop_assert_eq!(dec, expected);
        }
    }

    #[test]
    fn prop_decision_helpers_and_labels_consistent(
        policy in prop::option::of(arb_policy()),
        operation in arb_operation(),
        direction in arb_direction(),
        gate in arb_gate(),
        now in arb_timestamp(),
    ) {
        let decision = decide(policy.as_ref(), operation, direction, &gate, now);
        match decision {
            Decision::Allow => {
                prop_assert!(decision.is_allowed());
                prop_assert_eq!(decision.deny_reason(), None);
            }
            Decision::Deny(reason) => {
                prop_assert!(!decision.is_allowed());
                prop_assert_eq!(decision.deny_reason(), Some(reason));
                prop_assert!(!reason.as_str().is_empty());
            }
        }
        prop_assert!(!operation.as_str().is_empty());
        if let Some(p) = policy.as_ref() {
            prop_assert!(!p.class.as_str().is_empty());
        }
    }
}
