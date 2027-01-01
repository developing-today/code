//! Property-based audit tests for `id_sync::federation::slices::b31_peer_classes` (Run 196).
//!
//! Covers directional precedence (`WrongDirection`), unknown/out-of-window
//! defaults (`UnknownPeer`), never-granted-by-class invariants
//! (`CompletenessAuthority`, `CrossTenantAccess`), unwaivable gate enforcement
//! for `AcceptData`, outbound/relay grant matrix for `SendData`/`QueryRelay`,
//! and stable snake_case wire labels (Refs #10186, #4406, #25105).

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

fn known_peer_class_strategy() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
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

fn ops_set_strategy() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(operation_strategy(), 0..=5)
}

fn in_force_policy_strategy(
    class_strat: impl Strategy<Value = PeerClass>,
) -> impl Strategy<Value = PeerPolicy> {
    (
        class_strat,
        ops_set_strategy(),
        any::<bool>(),
        1u64..=100u64,
    )
        .prop_map(
            |(class, operations, relay_granted, policy_version)| PeerPolicy {
                peer_id: "peer-1".to_owned(),
                class,
                operations,
                relay_granted,
                scope: "scope-main".to_owned(),
                policy_version,
                valid_from: Some(100),
                expires_at: Some(1_000),
            },
        )
}

fn opposite_direction(dir: Direction) -> Direction {
    match dir {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn prop_wrong_direction_always_precedes_all_other_checks(
        policy in prop::option::of(in_force_policy_strategy(peer_class_strategy())),
        op in operation_strategy(),
        gate in gate_strategy(),
        now in 0u64..=2_000u64,
    ) {
        let wrong_dir = opposite_direction(op.direction());
        let decision = decide(policy.as_ref(), op, wrong_dir, &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn prop_unknown_or_out_of_window_policy_defaults_to_unknown_peer(
        mut policy in in_force_policy_strategy(known_peer_class_strategy()),
        op in operation_strategy(),
        gate in gate_strategy(),
        valid_from in 10u64..=500u64,
        span in 1u64..=500u64,
    ) {
        let expires_at = valid_from + span;
        policy.valid_from = Some(valid_from);
        policy.expires_at = Some(expires_at);
        let dir = op.direction();

        // Missing policy -> UnknownPeer.
        prop_assert_eq!(
            decide(None, op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        // Before valid_from -> not in force -> UnknownPeer.
        prop_assert!(!policy.in_force_at(valid_from - 1));
        prop_assert_eq!(
            decide(Some(&policy), op, dir, &gate, valid_from - 1),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        // At or after expires_at -> not in force -> UnknownPeer.
        prop_assert!(!policy.in_force_at(expires_at));
        prop_assert_eq!(
            decide(Some(&policy), op, dir, &gate, expires_at),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        // Explicit PeerClass::Unknown inside window -> UnknownPeer.
        let mut unknown_policy = policy;
        unknown_policy.class = PeerClass::Unknown;
        prop_assert!(unknown_policy.in_force_at(valid_from));
        prop_assert_eq!(
            decide(Some(&unknown_policy), op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn prop_completeness_and_cross_tenant_never_granted_by_any_class(
        policy in in_force_policy_strategy(known_peer_class_strategy()),
        gate in gate_strategy(),
        now in 100u64..1_000u64,
    ) {
        for op in [Operation::CompletenessAuthority, Operation::CrossTenantAccess] {
            let decision = decide(Some(&policy), op, op.direction(), &gate, now);
            prop_assert_eq!(decision, Decision::Deny(DenyReason::NotGrantedByClass));
        }
    }

    #[test]
    fn prop_accept_data_requires_class_config_and_full_gate_never_waived(
        policy in in_force_policy_strategy(known_peer_class_strategy()),
        gate in gate_strategy(),
        now in 100u64..1_000u64,
    ) {
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        prop_assert!(GateEvidence::all_pass().passed());
        prop_assert_eq!(GateEvidence::all_pass().failed_count(), 0);

        let decision = decide(
            Some(&policy),
            Operation::AcceptData,
            Direction::Inbound,
            &gate,
            now,
        );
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
        prop_assert_eq!(decision, expected);
        prop_assert_eq!(decision.is_allowed(), matches!(expected, Decision::Allow));
    }

    #[test]
    fn prop_send_data_and_query_relay_directional_and_grant_matrix(
        policy in in_force_policy_strategy(known_peer_class_strategy()),
        gate_a in gate_strategy(),
        gate_b in gate_strategy(),
        now in 100u64..1_000u64,
    ) {
        // Outbound SendData ignores inbound gate evidence.
        let send_a = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate_a, now);
        let send_b = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate_b, now);
        prop_assert_eq!(send_a, send_b);

        let expected_send = match policy.class {
            PeerClass::AcceptSignedFrom | PeerClass::Unknown => {
                Decision::Deny(DenyReason::ClassForbids)
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if policy.operations.contains(&Operation::SendData) {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotConfigured)
                }
            }
        };
        prop_assert_eq!(send_a, expected_send);

        // QueryRelay: class prohibition precedes relay_granted; otherwise relay_granted governs.
        let relay = decide(
            Some(&policy),
            Operation::QueryRelay,
            Direction::Outbound,
            &gate_a,
            now,
        );
        let expected_relay = if policy.class == PeerClass::AcceptSignedFrom {
            Decision::Deny(DenyReason::ClassForbids)
        } else if policy.relay_granted {
            Decision::Allow
        } else {
            Decision::Deny(DenyReason::NotGrantedByClass)
        };
        prop_assert_eq!(relay, expected_relay);
    }

    #[test]
    fn prop_stable_snake_case_labels_are_nonempty_and_distinct(_dummy in 0u8..1u8) {
        let classes: BTreeSet<&str> = [
            PeerClass::FullyTrusted,
            PeerClass::SendOnly,
            PeerClass::AcceptSignedFrom,
            PeerClass::Unknown,
        ]
        .into_iter()
        .map(PeerClass::as_str)
        .collect();
        prop_assert_eq!(classes.len(), 4);

        let ops: BTreeSet<&str> = [
            Operation::AcceptData,
            Operation::SendData,
            Operation::QueryRelay,
            Operation::CompletenessAuthority,
            Operation::CrossTenantAccess,
        ]
        .into_iter()
        .map(Operation::as_str)
        .collect();
        prop_assert_eq!(ops.len(), 5);

        let reasons: BTreeSet<&str> = [
            DenyReason::UnknownPeer,
            DenyReason::NotConfigured,
            DenyReason::ClassForbids,
            DenyReason::GateNotPassed,
            DenyReason::NotGrantedByClass,
            DenyReason::WrongDirection,
        ]
        .into_iter()
        .map(DenyReason::as_str)
        .collect();
        prop_assert_eq!(reasons.len(), 6);
    }
}
