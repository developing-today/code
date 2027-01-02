//! Property-based audit suite for `id_sync::federation::slices::b31_peer_classes`
//! (Run 226, `gemini-id-sync-audit-r226`, Refs #10186).
//!
//! Covers:
//! - Direction mismatch precedence (`DenyReason::WrongDirection`) ahead of policy/window/gate,
//!   and pairwise-distinct wire labels for `PeerClass`, `Operation`, and `DenyReason`.
//! - Restrictive unknown-peer default (`None`, `PeerClass::Unknown`, `now < valid_from`,
//!   `now >= expires_at`) returning `DenyReason::UnknownPeer` across all operations.
//! - Directional policy matrix for `AcceptData` and `SendData`, including mandatory
//!   non-bypassable `GateEvidence` enforcement for `PeerClass::FullyTrusted`.
//! - Non-escalation invariants: `CompletenessAuthority` and `CrossTenantAccess` are
//!   always `NotGrantedByClass`, and `QueryRelay` requires both outbound-permitting class
//!   (`ClassForbids` for `AcceptSignedFrom`) and explicit `relay_granted`.

#![forbid(unsafe_code)]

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

fn arb_ops_set() -> impl Strategy<Value = BTreeSet<Operation>> {
    (
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(a, s, q, c, x)| {
            let mut set = BTreeSet::new();
            if a {
                set.insert(Operation::AcceptData);
            }
            if s {
                set.insert(Operation::SendData);
            }
            if q {
                set.insert(Operation::QueryRelay);
            }
            if c {
                set.insert(Operation::CompletenessAuthority);
            }
            if x {
                set.insert(Operation::CrossTenantAccess);
            }
            set
        })
}

fn flip_direction(d: Direction) -> Direction {
    match d {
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
    policy_version: u64,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-audit".to_owned(),
        class,
        operations,
        relay_granted,
        scope: "scope-audit".to_owned(),
        policy_version,
        valid_from,
        expires_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Evaluating any operation in its opposite direction always returns
    /// `Decision::Deny(DenyReason::WrongDirection)`, regardless of policy or gate.
    #[test]
    fn wrong_direction_always_precedes_policy_and_gate(
        class in arb_class(),
        op in arb_operation(),
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        has_policy in any::<bool>(),
        now in any::<u64>(),
    ) {
        let wrong_dir = flip_direction(op.direction());
        let policy = make_policy(class, ops, relay_granted, None, None, 1);
        let policy_opt = if has_policy { Some(&policy) } else { None };
        let verdict = decide(policy_opt, op, wrong_dir, &gate, now);
        prop_assert_eq!(verdict, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!verdict.is_allowed());
        prop_assert_eq!(verdict.deny_reason(), Some(DenyReason::WrongDirection));

        // Verify GateEvidence::failed_count and passed() consistency.
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        prop_assert!(gate.failed_count() <= 4);

        // Wire labels are non-empty and pairwise distinct.
        let class_labels: BTreeSet<&str> = [
            PeerClass::FullyTrusted.as_str(),
            PeerClass::SendOnly.as_str(),
            PeerClass::AcceptSignedFrom.as_str(),
            PeerClass::Unknown.as_str(),
        ]
        .into_iter()
        .collect();
        prop_assert_eq!(class_labels.len(), 4);

        let op_labels: BTreeSet<&str> = [
            Operation::AcceptData.as_str(),
            Operation::SendData.as_str(),
            Operation::QueryRelay.as_str(),
            Operation::CompletenessAuthority.as_str(),
            Operation::CrossTenantAccess.as_str(),
        ]
        .into_iter()
        .collect();
        prop_assert_eq!(op_labels.len(), 5);

        let reason_labels: BTreeSet<&str> = [
            DenyReason::UnknownPeer.as_str(),
            DenyReason::NotConfigured.as_str(),
            DenyReason::ClassForbids.as_str(),
            DenyReason::GateNotPassed.as_str(),
            DenyReason::NotGrantedByClass.as_str(),
            DenyReason::WrongDirection.as_str(),
        ]
        .into_iter()
        .collect();
        prop_assert_eq!(reason_labels.len(), 6);
    }

    /// Missing policy, explicit `PeerClass::Unknown`, or any timestamp outside
    /// `[valid_from, expires_at)` defaults to `DenyReason::UnknownPeer`.
    #[test]
    fn unknown_peer_and_validity_window_boundaries_fail_closed(
        class in arb_class(),
        op in arb_operation(),
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        valid_from in 10_u64..=100_000_u64,
        span in 1_u64..=10_000_u64,
    ) {
        let dir = op.direction();
        let expires_at = valid_from.saturating_add(span);

        // No policy -> UnknownPeer
        prop_assert_eq!(
            decide(None, op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Explicit PeerClass::Unknown -> UnknownPeer even inside validity window
        let unknown_pol = make_policy(
            PeerClass::Unknown,
            ops.clone(),
            relay_granted,
            Some(valid_from),
            Some(expires_at),
            1,
        );
        prop_assert!(unknown_pol.in_force_at(valid_from));
        prop_assert_eq!(
            decide(Some(&unknown_pol), op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Before valid_from or at/after expires_at -> UnknownPeer for any class
        let bounded = make_policy(
            class,
            ops,
            relay_granted,
            Some(valid_from),
            Some(expires_at),
            2,
        );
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

    /// `AcceptData` and `SendData` follow exact directional class rules, require
    /// explicit configuration in `operations`, and `AcceptData` never waives the
    /// universal gate — even for `PeerClass::FullyTrusted`.
    #[test]
    fn accept_and_send_directional_matrix_and_non_bypassable_gate(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in 100_u64..=10_000_u64,
    ) {
        let policy = make_policy(class, ops.clone(), relay_granted, Some(0), Some(20_000), 3);

        // Inbound AcceptData
        let accept_verdict = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
        let expected_accept = match class {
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
        prop_assert_eq!(accept_verdict, expected_accept);

        // Outbound SendData (independent of GateEvidence)
        let send_verdict = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, now);
        let expected_send = match class {
            PeerClass::AcceptSignedFrom | PeerClass::Unknown => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if ops.contains(&Operation::SendData) {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotConfigured)
                }
            }
        };
        prop_assert_eq!(send_verdict, expected_send);
    }

    /// No peer class ever grants `CompletenessAuthority` or `CrossTenantAccess`,
    /// and `QueryRelay` requires both an outbound-permitting class and `relay_granted`.
    #[test]
    fn non_escalation_for_relay_completeness_and_cross_tenant(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in 0_u64..=50_000_u64,
    ) {
        let policy = make_policy(class, ops, relay_granted, None, None, 4);

        prop_assert_eq!(
            decide(Some(&policy), Operation::CompletenessAuthority, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
        prop_assert_eq!(
            decide(Some(&policy), Operation::CrossTenantAccess, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );

        let relay_verdict = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
        let expected_relay = if class == PeerClass::AcceptSignedFrom {
            Decision::Deny(DenyReason::ClassForbids)
        } else if relay_granted {
            Decision::Allow
        } else {
            Decision::Deny(DenyReason::NotGrantedByClass)
        };
        prop_assert_eq!(relay_verdict, expected_relay);
    }
}
