//! Property-based integration tests for `id_sync::federation::slices::b31_peer_classes`.
//!
//! Run 258 audit batch (`id-sync-audit-224530-b31-peer-classes-v1`).
//! Refs #10202, Refs #9110.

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

fn arb_policy() -> impl Strategy<Value = PeerPolicy> {
    (
        arb_peer_class(),
        proptest::collection::btree_set(arb_operation(), 0..=5),
        any::<bool>(),
        any::<u64>(),
        proptest::option::of(any::<u64>()),
        proptest::option::of(any::<u64>()),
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

fn expected_decision(
    policy: Option<&PeerPolicy>,
    operation: Operation,
    direction: Direction,
    gate: &GateEvidence,
    now: u64,
) -> Decision {
    if direction != operation.direction() {
        return Decision::Deny(DenyReason::WrongDirection);
    }
    let Some(p) = policy.filter(|p| p.in_force_at(now)) else {
        return Decision::Deny(DenyReason::UnknownPeer);
    };
    if p.class == PeerClass::Unknown {
        return Decision::Deny(DenyReason::UnknownPeer);
    }
    match operation {
        Operation::AcceptData => match p.class {
            PeerClass::SendOnly | PeerClass::Unknown => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                if !p.operations.contains(&Operation::AcceptData) {
                    Decision::Deny(DenyReason::NotConfigured)
                } else if !gate.passed() {
                    Decision::Deny(DenyReason::GateNotPassed)
                } else {
                    Decision::Allow
                }
            }
        },
        Operation::SendData => match p.class {
            PeerClass::AcceptSignedFrom | PeerClass::Unknown => {
                Decision::Deny(DenyReason::ClassForbids)
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if p.operations.contains(&Operation::SendData) {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotConfigured)
                }
            }
        },
        Operation::QueryRelay => {
            if p.class == PeerClass::AcceptSignedFrom {
                Decision::Deny(DenyReason::ClassForbids)
            } else if p.relay_granted {
                Decision::Allow
            } else {
                Decision::Deny(DenyReason::NotGrantedByClass)
            }
        }
        Operation::CompletenessAuthority | Operation::CrossTenantAccess => {
            Decision::Deny(DenyReason::NotGrantedByClass)
        }
    }
}

proptest! {
    /// Verifies `PeerPolicy::in_force_at` half-open `[valid_from, expires_at)`
    /// semantics, including unbounded and inverted windows.
    #[test]
    fn policy_in_force_window_semantics(
        valid_from in proptest::option::of(any::<u64>()),
        expires_at in proptest::option::of(any::<u64>()),
        now in any::<u64>(),
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-win".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: BTreeSet::new(),
            relay_granted: false,
            scope: "scope".to_owned(),
            policy_version: 1,
            valid_from,
            expires_at,
        };
        let after_start = valid_from.is_none_or(|from| now >= from);
        let before_end = expires_at.is_none_or(|until| now < until);
        prop_assert_eq!(policy.in_force_at(now), after_start && before_end);

        if let (Some(from), Some(until)) = (valid_from, expires_at) {
            if from >= until {
                prop_assert!(!policy.in_force_at(now));
            }
        }
        if let Some(until) = expires_at {
            prop_assert!(!policy.in_force_at(until));
        }
    }

    /// Verifies `GateEvidence::passed` and `failed_count` consistency across
    /// all 16 combinations of gate checks.
    #[test]
    fn gate_evidence_passed_and_failed_count_consistent(gate in arb_gate()) {
        let count = gate.failed_count();
        prop_assert!(count <= 4);
        prop_assert_eq!(gate.passed(), count == 0);
        prop_assert_eq!(
            gate.passed(),
            gate.signature_valid
                && gate.signer_authorized
                && gate.semantically_valid
                && gate.scope_authorized
        );
    }

    /// Verifies the full directional policy matrix against the specification
    /// across arbitrary policies, operations, directions, gates, and instants.
    #[test]
    fn decide_matches_directional_policy_matrix(
        policy in proptest::option::of(arb_policy()),
        operation in arb_operation(),
        direction in arb_direction(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let actual = decide(policy.as_ref(), operation, direction, &gate, now);
        let expected = expected_decision(policy.as_ref(), operation, direction, &gate, now);
        prop_assert_eq!(actual, expected);
        prop_assert_eq!(actual.is_allowed(), matches!(expected, Decision::Allow));
        match actual {
            Decision::Allow => prop_assert_eq!(actual.deny_reason(), None),
            Decision::Deny(reason) => {
                prop_assert_eq!(actual.deny_reason(), Some(reason));
                prop_assert!(!reason.as_str().is_empty());
            }
        }
    }

    /// Verifies that no peer class ever grants `CompletenessAuthority` or
    /// `CrossTenantAccess`, and `AcceptData` never bypasses a failing gate
    /// (even for `FullyTrusted`).
    #[test]
    fn never_bypasses_gate_or_grants_forbidden_authority(
        policy in arb_policy(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        for forbidden in [Operation::CompletenessAuthority, Operation::CrossTenantAccess] {
            let d = decide(Some(&policy), forbidden, forbidden.direction(), &gate, now);
            prop_assert!(!d.is_allowed());
        }
        if !gate.passed() {
            let d = decide(
                Some(&policy),
                Operation::AcceptData,
                Direction::Inbound,
                &gate,
                now,
            );
            prop_assert!(!d.is_allowed());
        }
    }

    /// Verifies that `decide` ignores `GateEvidence` for `Outbound` operations
    /// (`SendData` and `QueryRelay`).
    #[test]
    fn outbound_operations_ignore_gate_evidence(
        policy in proptest::option::of(arb_policy()),
        gate_a in arb_gate(),
        gate_b in arb_gate(),
        now in any::<u64>(),
    ) {
        for op in [Operation::SendData, Operation::QueryRelay] {
            let da = decide(policy.as_ref(), op, Direction::Outbound, &gate_a, now);
            let db = decide(policy.as_ref(), op, Direction::Outbound, &gate_b, now);
            prop_assert_eq!(da, db);
        }
    }
}
