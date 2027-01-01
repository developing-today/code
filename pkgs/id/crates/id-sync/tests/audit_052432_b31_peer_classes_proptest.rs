#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_sync::federation::slices::b31_peer_classes` (#10186).
//!
//! Covers:
//! 1. Direction mismatch always precedes all other policy/gate checks (`WrongDirection`).
//! 2. `None` policy, `PeerClass::Unknown`, and out-of-window timestamps default to `UnknownPeer`.
//! 3. Inbound `AcceptData` never waives `GateEvidence` even for `FullyTrusted`.
//! 4. Outbound `SendData` class/operation matrix independent of `GateEvidence`.
//! 5. `QueryRelay` requires an outbound-capable class plus explicit `relay_granted`.
//! 6. `CompletenessAuthority` and `CrossTenantAccess` are never granted by any class.
//! 7. `Decision`, `GateEvidence`, `PeerClass`, `Operation`, and `DenyReason` helper consistency.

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

fn non_unknown_class_strategy() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
    ]
}

fn direction_strategy() -> impl Strategy<Value = Direction> {
    prop_oneof![Just(Direction::Inbound), Just(Direction::Outbound)]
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

fn policy_strategy(
    class_strat: impl Strategy<Value = PeerClass>,
) -> impl Strategy<Value = PeerPolicy> {
    (
        "[a-z0-9_-]{1,12}",
        class_strat,
        ops_set_strategy(),
        any::<bool>(),
        "[a-z0-9_-]{1,12}",
        any::<u64>(),
        prop::option::of(0_u64..10_000),
        prop::option::of(0_u64..10_000),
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
            )| {
                PeerPolicy {
                    peer_id,
                    class,
                    operations,
                    relay_granted,
                    scope,
                    policy_version,
                    valid_from,
                    expires_at,
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn wrong_direction_always_precedes_every_other_check(
        policy in prop::option::of(policy_strategy(peer_class_strategy())),
        op in operation_strategy(),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        let wrong_dir = match op.direction() {
            Direction::Inbound => Direction::Outbound,
            Direction::Outbound => Direction::Inbound,
        };
        let verdict = decide(policy.as_ref(), op, wrong_dir, &gate, now);
        prop_assert_eq!(verdict, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!verdict.is_allowed());
        prop_assert_eq!(verdict.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn unknown_or_out_of_window_policy_defaults_to_unknown_peer(
        mut policy in policy_strategy(peer_class_strategy()),
        op in operation_strategy(),
        gate in gate_strategy(),
        now in 0_u64..10_000,
    ) {
        let dir = op.direction();
        prop_assert_eq!(
            decide(None, op, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        let expected_in_force = policy.valid_from.is_none_or(|f| now >= f)
            && policy.expires_at.is_none_or(|u| now < u);
        prop_assert_eq!(policy.in_force_at(now), expected_in_force);

        if !expected_in_force || policy.class == PeerClass::Unknown {
            prop_assert_eq!(
                decide(Some(&policy), op, dir, &gate, now),
                Decision::Deny(DenyReason::UnknownPeer)
            );
        }

        policy.class = PeerClass::Unknown;
        policy.valid_from = None;
        policy.expires_at = None;
        prop_assert_eq!(
            decide(Some(&policy), op, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn inbound_accept_never_waives_gate_even_for_fully_trusted(
        mut policy in policy_strategy(non_unknown_class_strategy()),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        policy.valid_from = None;
        policy.expires_at = None;
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        prop_assert!(gate.failed_count() <= 4);

        let verdict = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
        let expected = match policy.class {
            PeerClass::SendOnly | PeerClass::Unknown => Decision::Deny(DenyReason::ClassForbids),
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
        prop_assert_eq!(verdict, expected);
    }

    #[test]
    fn outbound_send_class_and_operation_matrix(
        mut policy in policy_strategy(non_unknown_class_strategy()),
        gate_a in gate_strategy(),
        gate_b in gate_strategy(),
        now in any::<u64>(),
    ) {
        policy.valid_from = None;
        policy.expires_at = None;

        let v_a = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate_a, now);
        let v_b = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate_b, now);
        prop_assert_eq!(v_a, v_b);

        let expected = match policy.class {
            PeerClass::AcceptSignedFrom | PeerClass::Unknown => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if policy.operations.contains(&Operation::SendData) {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotConfigured)
                }
            }
        };
        prop_assert_eq!(v_a, expected);
    }

    #[test]
    fn query_relay_requires_outbound_class_and_explicit_grant(
        mut policy in policy_strategy(non_unknown_class_strategy()),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        policy.valid_from = None;
        policy.expires_at = None;

        let verdict = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
        let expected = if policy.class == PeerClass::AcceptSignedFrom {
            Decision::Deny(DenyReason::ClassForbids)
        } else if policy.relay_granted {
            Decision::Allow
        } else {
            Decision::Deny(DenyReason::NotGrantedByClass)
        };
        prop_assert_eq!(verdict, expected);
    }

    #[test]
    fn completeness_and_cross_tenant_never_granted_by_any_class(
        mut policy in policy_strategy(non_unknown_class_strategy()),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        policy.valid_from = None;
        policy.expires_at = None;
        policy.relay_granted = true;
        policy.operations.insert(Operation::CompletenessAuthority);
        policy.operations.insert(Operation::CrossTenantAccess);

        prop_assert_eq!(
            decide(Some(&policy), Operation::CompletenessAuthority, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
        prop_assert_eq!(
            decide(Some(&policy), Operation::CrossTenantAccess, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
    }

    #[test]
    fn decision_and_label_helpers_consistency(
        policy in prop::option::of(policy_strategy(peer_class_strategy())),
        op in operation_strategy(),
        dir in direction_strategy(),
        gate in gate_strategy(),
        now in 0_u64..10_000,
    ) {
        let verdict = decide(policy.as_ref(), op, dir, &gate, now);
        prop_assert_eq!(verdict.is_allowed(), verdict.deny_reason().is_none());
        if let Some(reason) = verdict.deny_reason() {
            let label = reason.as_str();
            prop_assert!(!label.is_empty());
            prop_assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        }
        let op_label = op.as_str();
        prop_assert!(!op_label.is_empty());
        prop_assert!(op_label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        if let Some(p) = &policy {
            let cls_label = p.class.as_str();
            prop_assert!(!cls_label.is_empty());
            prop_assert!(cls_label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        }
        prop_assert!(GateEvidence::all_pass().passed());
        prop_assert_eq!(GateEvidence::all_pass().failed_count(), 0);
    }
}
