//! Property-based integration tests for
//! [`id_sync::federation::slices::b31_peer_classes`].
//!
//! Exercises the pure directional peer-class policy matrix from the external
//! crate boundary (Refs #10186, #4406):
//! - `GateEvidence::passed` / `GateEvidence::failed_count` invariants across all
//!   boolean combinations.
//! - `PeerPolicy::in_force_at` half-open `[valid_from, expires_at)` boundaries,
//!   `u64::MIN`/`u64::MAX` edges, and fail-closed inverted/empty windows.
//! - Evaluation precedence in `decide`: `WrongDirection` -> `UnknownPeer` ->
//!   class/config/gate checks.
//! - `AcceptData` never waives any gate bit (including for `FullyTrusted`),
//!   `SendData` is invariant to inbound `GateEvidence`, `QueryRelay` checks
//!   class before `relay_granted`, and `CompletenessAuthority` /
//!   `CrossTenantAccess` are unconditionally denied for all classes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use proptest::prelude::*;

fn flip_direction(dir: Direction) -> Direction {
    match dir {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

fn arb_peer_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::Unknown),
    ]
}

fn arb_known_peer_class() -> impl Strategy<Value = PeerClass> {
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

fn arb_operations_set() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(arb_operation(), 0..=5)
}

fn arb_gate_evidence() -> impl Strategy<Value = GateEvidence> {
    (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(signature_valid, signer_authorized, semantically_valid, scope_authorized)| GateEvidence {
            signature_valid,
            signer_authorized,
            semantically_valid,
            scope_authorized,
        },
    )
}

fn arb_peer_policy_with_class(
    class_strat: impl Strategy<Value = PeerClass>,
) -> impl Strategy<Value = PeerPolicy> {
    (
        ".{0,24}",
        class_strat,
        arb_operations_set(),
        any::<bool>(),
        ".{0,24}",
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

#[test]
fn labels_are_distinct_non_empty_snake_case() {
    let classes: BTreeSet<&str> = [
        PeerClass::FullyTrusted,
        PeerClass::SendOnly,
        PeerClass::AcceptSignedFrom,
        PeerClass::Unknown,
    ]
    .into_iter()
    .map(PeerClass::as_str)
    .collect();
    assert_eq!(classes.len(), 4);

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
    assert_eq!(ops.len(), 5);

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
    assert_eq!(reasons.len(), 6);

    for label in classes.into_iter().chain(ops).chain(reasons) {
        assert!(!label.is_empty());
        assert!(
            label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_')
        );
    }
}

proptest! {
    #[test]
    fn gate_evidence_passed_and_failed_count_invariants(gate in arb_gate_evidence()) {
        let count = gate.failed_count();
        prop_assert!(count <= 4);
        prop_assert_eq!(gate.passed(), count == 0);
        let expected_pass = gate.signature_valid
            && gate.signer_authorized
            && gate.semantically_valid
            && gate.scope_authorized;
        prop_assert_eq!(gate.passed(), expected_pass);
        if expected_pass {
            prop_assert_eq!(gate, GateEvidence::all_pass());
        }
    }

    #[test]
    fn policy_validity_window_half_open_and_fail_closed(
        valid_from in prop::option::of(any::<u64>()),
        expires_at in prop::option::of(any::<u64>()),
        now in any::<u64>(),
    ) {
        let policy = PeerPolicy {
            peer_id: String::from("peer-a"),
            class: PeerClass::FullyTrusted,
            operations: BTreeSet::new(),
            relay_granted: false,
            scope: String::from("scope-a"),
            policy_version: 1,
            valid_from,
            expires_at,
        };

        let after_start = valid_from.is_none_or(|from| now >= from);
        let before_end = expires_at.is_none_or(|until| now < until);
        prop_assert_eq!(policy.in_force_at(now), after_start && before_end);

        if let (Some(from), Some(until)) = (valid_from, expires_at)
            && from >= until
        {
            prop_assert!(!policy.in_force_at(now));
        }
        if let Some(until) = expires_at {
            prop_assert!(!policy.in_force_at(until));
        }
    }

    #[test]
    fn wrong_direction_precedes_every_other_check(
        policy in prop::option::of(arb_peer_policy_with_class(arb_peer_class())),
        op in arb_operation(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let wrong = flip_direction(op.direction());
        let verdict = decide(policy.as_ref(), op, wrong, &gate, now);
        prop_assert_eq!(verdict, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!verdict.is_allowed());
        prop_assert_eq!(verdict.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn missing_unknown_or_out_of_window_policy_denies_as_unknown_peer(
        policy in prop::option::of(arb_peer_policy_with_class(arb_peer_class())),
        op in arb_operation(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let is_unknown = policy.as_ref().is_none_or(|p| {
            !p.in_force_at(now) || p.class == PeerClass::Unknown
        });
        prop_assume!(is_unknown);

        let verdict = decide(policy.as_ref(), op, op.direction(), &gate, now);
        prop_assert_eq!(verdict, Decision::Deny(DenyReason::UnknownPeer));
    }

    #[test]
    fn accept_data_enforces_class_config_and_full_gate(
        mut policy in arb_peer_policy_with_class(arb_known_peer_class()),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        policy.valid_from = None;
        policy.expires_at = None;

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
        prop_assert_eq!(verdict.is_allowed(), verdict.deny_reason().is_none());
    }

    #[test]
    fn send_data_enforces_class_and_config_independently_of_gate(
        mut policy in arb_peer_policy_with_class(arb_known_peer_class()),
        gate_a in arb_gate_evidence(),
        gate_b in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        policy.valid_from = None;
        policy.expires_at = None;

        let verdict_a = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate_a, now);
        let verdict_b = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate_b, now);
        prop_assert_eq!(verdict_a, verdict_b);

        let expected = match policy.class {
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
        prop_assert_eq!(verdict_a, expected);
    }

    #[test]
    fn query_relay_checks_class_before_relay_grant(
        mut policy in arb_peer_policy_with_class(arb_known_peer_class()),
        gate in arb_gate_evidence(),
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
    fn completeness_and_cross_tenant_are_never_granted(
        mut policy in arb_peer_policy_with_class(arb_known_peer_class()),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
        cross_tenant in any::<bool>(),
    ) {
        policy.valid_from = None;
        policy.expires_at = None;

        let op = if cross_tenant {
            Operation::CrossTenantAccess
        } else {
            Operation::CompletenessAuthority
        };
        let verdict = decide(Some(&policy), op, Direction::Inbound, &gate, now);
        prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotGrantedByClass));
    }
}
