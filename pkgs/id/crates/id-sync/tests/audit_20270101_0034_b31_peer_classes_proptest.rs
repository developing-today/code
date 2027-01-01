//! Property-based audit tests for `id_sync::federation::slices::b31_peer_classes`.
//!
//! Covers the full directional policy matrix across `PeerClass`, `Operation`,
//! `Direction`, `GateEvidence`, and `PeerPolicy` validity windows:
//! - Direction mismatch always yields `WrongDirection`
//! - Missing policy, `PeerClass::Unknown`, or out-of-window timestamps yield `UnknownPeer`
//! - `FullyTrusted` never bypasses `GateEvidence` or unconfigured operations
//! - `SendOnly` forbids inbound acceptance; `AcceptSignedFrom` forbids outbound sends & relay
//! - `QueryRelay` requires both outbound-capable class and `relay_granted == true`
//! - `CompletenessAuthority` and `CrossTenantAccess` are never granted by any class

#![allow(clippy::unwrap_used, clippy::expect_used)]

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
    prop::collection::btree_set(arb_operation(), 0..=5)
}

fn make_policy(
    class: PeerClass,
    operations: BTreeSet<Operation>,
    relay_granted: bool,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-1".to_owned(),
        class,
        operations,
        relay_granted,
        scope: "world:main".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// `GateEvidence::passed()` holds iff `failed_count() == 0`, and
    /// `failed_count()` is always in `0..=4`.
    #[test]
    fn gate_evidence_passed_and_failed_count_agree(gate in arb_gate()) {
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
    }

    /// Evaluating any operation in the opposite of `operation.direction()` always
    /// returns `Deny(WrongDirection)` regardless of policy, class, or gate.
    #[test]
    fn wrong_direction_always_denies_first(
        class in arb_class(),
        op in arb_operation(),
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        has_policy in any::<bool>(),
        now in any::<u64>(),
    ) {
        let wrong_dir = match op.direction() {
            Direction::Inbound => Direction::Outbound,
            Direction::Outbound => Direction::Inbound,
        };
        let policy = make_policy(class, ops, relay_granted, None, None);
        let policy_ref = has_policy.then_some(&policy);
        let decision = decide(policy_ref, op, wrong_dir, &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
    }

    /// Missing policy, `PeerClass::Unknown`, or timestamps strictly before
    /// `valid_from` or at/after `expires_at` all evaluate to `UnknownPeer`.
    #[test]
    fn unknown_or_out_of_window_policy_denies_as_unknown_peer(
        class in arb_class(),
        op in arb_operation(),
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        valid_from in 10u64..=10_000,
        span in 1u64..=10_000,
    ) {
        let dir = op.direction();
        let expires_at = valid_from + span;

        // No policy -> UnknownPeer.
        prop_assert_eq!(
            decide(None, op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Explicit PeerClass::Unknown -> UnknownPeer even in-window.
        let unknown_policy = make_policy(
            PeerClass::Unknown,
            ops.clone(),
            relay_granted,
            Some(valid_from),
            Some(expires_at),
        );
        prop_assert!(unknown_policy.in_force_at(valid_from));
        prop_assert_eq!(
            decide(Some(&unknown_policy), op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Before valid_from or at expires_at -> not in force -> UnknownPeer.
        let bounded = make_policy(
            class,
            ops,
            relay_granted,
            Some(valid_from),
            Some(expires_at),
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

    /// Full directional matrix invariant for active non-unknown policies:
    /// - `AcceptData`: allowed iff class in {FullyTrusted, AcceptSignedFrom},
    ///   configured in `operations`, AND `gate.passed()`.
    /// - `SendData`: allowed iff class in {FullyTrusted, SendOnly} and configured.
    /// - `QueryRelay`: `AcceptSignedFrom` -> `ClassForbids`; otherwise allowed iff `relay_granted`.
    /// - `CompletenessAuthority` / `CrossTenantAccess`: always `NotGrantedByClass`.
    #[test]
    fn active_policy_matches_directional_matrix_rules(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        op in arb_operation(),
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in 100u64..=10_000,
    ) {
        let policy = make_policy(class, ops.clone(), relay_granted, Some(0), Some(20_000));
        let decision = decide(Some(&policy), op, op.direction(), &gate, now);

        let expected = match op {
            Operation::AcceptData => match class {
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
            },
            Operation::SendData => match class {
                PeerClass::AcceptSignedFrom | PeerClass::Unknown => {
                    Decision::Deny(DenyReason::ClassForbids)
                }
                PeerClass::FullyTrusted | PeerClass::SendOnly => {
                    if ops.contains(&Operation::SendData) {
                        Decision::Allow
                    } else {
                        Decision::Deny(DenyReason::NotConfigured)
                    }
                }
            },
            Operation::QueryRelay => {
                if class == PeerClass::AcceptSignedFrom {
                    Decision::Deny(DenyReason::ClassForbids)
                } else if relay_granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotGrantedByClass)
                }
            }
            Operation::CompletenessAuthority | Operation::CrossTenantAccess => {
                Decision::Deny(DenyReason::NotGrantedByClass)
            }
        };

        prop_assert_eq!(decision, expected);
        prop_assert_eq!(decision.is_allowed(), expected == Decision::Allow);
    }
}

#[test]
fn fully_trusted_never_waives_any_single_gate_check() {
    let mut ops = BTreeSet::new();
    ops.insert(Operation::AcceptData);
    let policy = make_policy(PeerClass::FullyTrusted, ops, true, None, None);

    let failing_gates = [
        GateEvidence {
            signature_valid: false,
            ..GateEvidence::all_pass()
        },
        GateEvidence {
            signer_authorized: false,
            ..GateEvidence::all_pass()
        },
        GateEvidence {
            semantically_valid: false,
            ..GateEvidence::all_pass()
        },
        GateEvidence {
            scope_authorized: false,
            ..GateEvidence::all_pass()
        },
    ];
    for gate in failing_gates {
        assert_eq!(gate.failed_count(), 1);
        assert_eq!(
            decide(
                Some(&policy),
                Operation::AcceptData,
                Direction::Inbound,
                &gate,
                100
            ),
            Decision::Deny(DenyReason::GateNotPassed)
        );
    }
    assert_eq!(
        decide(
            Some(&policy),
            Operation::AcceptData,
            Direction::Inbound,
            &GateEvidence::all_pass(),
            100,
        ),
        Decision::Allow
    );
}
