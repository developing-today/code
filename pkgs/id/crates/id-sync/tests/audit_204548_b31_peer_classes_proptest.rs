//! Property-based tests for `id_sync::federation::slices::b31_peer_classes` (#10186).
//!
//! Producer audit batch: Run 208 (`id-sync-audit-204548-b31-peer-classes-v1`).
//! Statically audited; awaits consumer compilation and execution.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn arb_operations_set() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(arb_operation(), 0..=5)
}

fn arb_policy() -> impl Strategy<Value = PeerPolicy> {
    (
        "[a-z0-9_-]{1,12}",
        arb_peer_class(),
        arb_operations_set(),
        any::<bool>(),
        "[a-z0-9_-]{1,12}",
        any::<u64>(),
        prop::option::of(any::<u64>()),
        prop::option::of(any::<u64>()),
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

const fn opposite_direction(dir: Direction) -> Direction {
    match dir {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

proptest! {
    #[test]
    fn prop_wrong_direction_precedes_all_other_checks(
        policy in prop::option::of(arb_policy()),
        op in arb_operation(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let wrong_dir = opposite_direction(op.direction());
        let decision = decide(policy.as_ref(), op, wrong_dir, &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
    }

    #[test]
    fn prop_unknown_or_out_of_window_policy_yields_unknown_peer(
        mut policy in arb_policy(),
        op in arb_operation(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let dir = op.direction();

        // No policy at all -> UnknownPeer
        prop_assert_eq!(
            decide(None, op, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Explicit PeerClass::Unknown -> UnknownPeer
        let mut unknown_pol = policy.clone();
        unknown_pol.class = PeerClass::Unknown;
        prop_assert_eq!(
            decide(Some(&unknown_pol), op, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Out-of-window policy -> UnknownPeer
        if !policy.in_force_at(now) {
            prop_assert_eq!(
                decide(Some(&policy), op, dir, &gate, now),
                Decision::Deny(DenyReason::UnknownPeer)
            );
        }

        // Inverted window valid_from >= expires_at is never in force.
        policy.valid_from = Some(now);
        policy.expires_at = Some(now);
        prop_assert!(!policy.in_force_at(now));
        prop_assert_eq!(
            decide(Some(&policy), op, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn prop_gate_evidence_and_no_waiver_even_for_fully_trusted(
        mut policy in arb_policy(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);

        policy.class = PeerClass::FullyTrusted;
        policy.valid_from = None;
        policy.expires_at = None;
        policy.operations.insert(Operation::AcceptData);

        let decision = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
        if gate.passed() {
            prop_assert_eq!(decision, Decision::Allow);
        } else {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::GateNotPassed));
        }
    }

    #[test]
    fn prop_directional_class_isolation_and_config_gating(
        mut policy in arb_policy(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        policy.valid_from = None;
        policy.expires_at = None;

        // SendOnly forbids inbound AcceptData regardless of config or gate.
        let mut send_only = policy.clone();
        send_only.class = PeerClass::SendOnly;
        send_only.operations.insert(Operation::AcceptData);
        prop_assert_eq!(
            decide(
                Some(&send_only),
                Operation::AcceptData,
                Direction::Inbound,
                &GateEvidence::all_pass(),
                now,
            ),
            Decision::Deny(DenyReason::ClassForbids)
        );

        // AcceptSignedFrom forbids outbound SendData and QueryRelay regardless of grants.
        let mut accept_only = policy.clone();
        accept_only.class = PeerClass::AcceptSignedFrom;
        accept_only.operations.insert(Operation::SendData);
        accept_only.relay_granted = true;
        prop_assert_eq!(
            decide(Some(&accept_only), Operation::SendData, Direction::Outbound, &gate, now),
            Decision::Deny(DenyReason::ClassForbids)
        );
        prop_assert_eq!(
            decide(Some(&accept_only), Operation::QueryRelay, Direction::Outbound, &gate, now),
            Decision::Deny(DenyReason::ClassForbids)
        );

        // FullyTrusted requires explicit operation configuration for SendData.
        let mut ft = policy;
        ft.class = PeerClass::FullyTrusted;
        let send_decision = decide(Some(&ft), Operation::SendData, Direction::Outbound, &gate, now);
        if ft.operations.contains(&Operation::SendData) {
            prop_assert_eq!(send_decision, Decision::Allow);
        } else {
            prop_assert_eq!(send_decision, Decision::Deny(DenyReason::NotConfigured));
        }
    }

    #[test]
    fn prop_query_relay_and_never_granted_operations(
        mut policy in arb_policy(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        policy.valid_from = None;
        policy.expires_at = None;
        if policy.class == PeerClass::Unknown {
            policy.class = PeerClass::FullyTrusted;
        }

        // CompletenessAuthority and CrossTenantAccess are never granted by any class.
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

        // QueryRelay requires outbound-capable class AND explicit relay_granted.
        let relay_decision = decide(
            Some(&policy),
            Operation::QueryRelay,
            Direction::Outbound,
            &gate,
            now,
        );
        match policy.class {
            PeerClass::AcceptSignedFrom => {
                prop_assert_eq!(relay_decision, Decision::Deny(DenyReason::ClassForbids));
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if policy.relay_granted {
                    prop_assert_eq!(relay_decision, Decision::Allow);
                } else {
                    prop_assert_eq!(
                        relay_decision,
                        Decision::Deny(DenyReason::NotGrantedByClass)
                    );
                }
            }
            PeerClass::Unknown => unreachable!(),
        }
    }

    #[test]
    fn prop_decision_helpers_and_labels_consistent(
        policy in prop::option::of(arb_policy()),
        op in arb_operation(),
        dir in arb_direction(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let decision = decide(policy.as_ref(), op, dir, &gate, now);
        prop_assert_eq!(decision.is_allowed(), decision.deny_reason().is_none());
        if let Some(reason) = decision.deny_reason() {
            prop_assert!(!reason.as_str().is_empty());
        }
        prop_assert!(!op.as_str().is_empty());
    }
}
