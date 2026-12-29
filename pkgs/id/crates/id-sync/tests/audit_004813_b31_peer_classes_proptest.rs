//! Property-based integration tests for [`id_sync::federation::slices::b31_peer_classes`] (#10186).
//!
//! Run 92 audit (`seed 056c249156e47712`, `base_sha 03f49ee5c97d1b6072eb45361929e7701cb1b650`).
//! Verifies directional precedence, unknown/out-of-window restrictive defaults, universal gate
//! non-waivability for `AcceptData`, directional isolation (`SendOnly` vs `AcceptSignedFrom`),
//! never-granted-by-class operations (`CompletenessAuthority`, `CrossTenantAccess`), and helper
//! invariants on `GateEvidence`, `Decision`, `PeerClass`, `Operation`, and `DenyReason`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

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
        arb_peer_class(),
        arb_operations_set(),
        any::<bool>(),
        any::<u64>(),
        prop::option::of(0_u64..1_000),
        prop::option::of(0_u64..1_000),
    )
        .prop_map(
            |(class, operations, relay_granted, policy_version, valid_from, expires_at)| {
                PeerPolicy {
                    peer_id: "peer-prop".to_owned(),
                    class,
                    operations,
                    relay_granted,
                    scope: "scope-prop".to_owned(),
                    policy_version,
                    valid_from,
                    expires_at,
                }
            },
        )
}

const fn opposite(dir: Direction) -> Direction {
    match dir {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

proptest! {
    #[test]
    fn prop_wrong_direction_always_precedes_all_other_checks(
        policy in prop::option::of(arb_policy()),
        op in arb_operation(),
        gate in arb_gate(),
        now in 0_u64..1_200,
    ) {
        let decision = decide(policy.as_ref(), op, opposite(op.direction()), &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn prop_unknown_or_out_of_window_policy_defaults_to_unknown_peer(
        policy in prop::option::of(arb_policy()),
        op in arb_operation(),
        gate in arb_gate(),
        now in 0_u64..1_200,
    ) {
        let is_unknown = match &policy {
            None => true,
            Some(p) => p.class == PeerClass::Unknown || !p.in_force_at(now),
        };
        if is_unknown {
            let decision = decide(policy.as_ref(), op, op.direction(), &gate, now);
            prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer));
        }
    }

    #[test]
    fn prop_accept_data_never_waives_universal_gate(
        mut policy in arb_policy(),
        gate in arb_gate(),
        now in 100_u64..200,
    ) {
        policy.valid_from = Some(0);
        policy.expires_at = Some(1_000);
        prop_assume!(policy.class != PeerClass::Unknown);

        let decision = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
        if decision.is_allowed() {
            prop_assert!(gate.passed());
            prop_assert_eq!(gate.failed_count(), 0);
            prop_assert!(policy.operations.contains(&Operation::AcceptData));
            prop_assert!(matches!(
                policy.class,
                PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom
            ));
        }

        match policy.class {
            PeerClass::SendOnly => {
                prop_assert_eq!(decision, Decision::Deny(DenyReason::ClassForbids));
            }
            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                if !policy.operations.contains(&Operation::AcceptData) {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::NotConfigured));
                } else if !gate.passed() {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::GateNotPassed));
                } else {
                    prop_assert_eq!(decision, Decision::Allow);
                }
            }
            PeerClass::Unknown => {}
        }
    }

    #[test]
    fn prop_outbound_isolation_and_relay_grant_semantics(
        mut policy in arb_policy(),
        gate in arb_gate(),
        now in 100_u64..200,
    ) {
        policy.valid_from = Some(0);
        policy.expires_at = Some(1_000);
        prop_assume!(policy.class != PeerClass::Unknown);

        let send_dec = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, now);
        let send_alt = decide(
            Some(&policy),
            Operation::SendData,
            Direction::Outbound,
            &GateEvidence::all_pass(),
            now,
        );
        prop_assert_eq!(send_dec, send_alt);

        let relay_dec = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
        let relay_alt = decide(
            Some(&policy),
            Operation::QueryRelay,
            Direction::Outbound,
            &GateEvidence::default(),
            now,
        );
        prop_assert_eq!(relay_dec, relay_alt);

        match policy.class {
            PeerClass::AcceptSignedFrom => {
                prop_assert_eq!(send_dec, Decision::Deny(DenyReason::ClassForbids));
                prop_assert_eq!(relay_dec, Decision::Deny(DenyReason::ClassForbids));
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if policy.operations.contains(&Operation::SendData) {
                    prop_assert_eq!(send_dec, Decision::Allow);
                } else {
                    prop_assert_eq!(send_dec, Decision::Deny(DenyReason::NotConfigured));
                }
                if policy.relay_granted {
                    prop_assert_eq!(relay_dec, Decision::Allow);
                } else {
                    prop_assert_eq!(relay_dec, Decision::Deny(DenyReason::NotGrantedByClass));
                }
            }
            PeerClass::Unknown => {}
        }
    }

    #[test]
    fn prop_completeness_and_cross_tenant_never_granted_by_class(
        mut policy in arb_policy(),
        now in 100_u64..200,
    ) {
        policy.valid_from = Some(0);
        policy.expires_at = Some(1_000);
        policy.relay_granted = true;
        policy.operations.insert(Operation::CompletenessAuthority);
        policy.operations.insert(Operation::CrossTenantAccess);
        prop_assume!(policy.class != PeerClass::Unknown);

        let gate = GateEvidence::all_pass();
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
    fn prop_gate_evidence_and_decision_helper_invariants(
        policy in prop::option::of(arb_policy()),
        op in arb_operation(),
        gate in arb_gate(),
        now in 0_u64..1_200,
    ) {
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.failed_count() == 0, gate.passed());

        let decision = decide(policy.as_ref(), op, op.direction(), &gate, now);
        prop_assert_eq!(decision.is_allowed(), decision.deny_reason().is_none());
    }
}

#[test]
fn wire_labels_are_unique_non_empty_snake_case() {
    let classes = [
        PeerClass::FullyTrusted.as_str(),
        PeerClass::SendOnly.as_str(),
        PeerClass::AcceptSignedFrom.as_str(),
        PeerClass::Unknown.as_str(),
    ];
    let ops = [
        Operation::AcceptData.as_str(),
        Operation::SendData.as_str(),
        Operation::QueryRelay.as_str(),
        Operation::CompletenessAuthority.as_str(),
        Operation::CrossTenantAccess.as_str(),
    ];
    let reasons = [
        DenyReason::UnknownPeer.as_str(),
        DenyReason::NotConfigured.as_str(),
        DenyReason::ClassForbids.as_str(),
        DenyReason::GateNotPassed.as_str(),
        DenyReason::NotGrantedByClass.as_str(),
        DenyReason::WrongDirection.as_str(),
    ];

    for group in [&classes[..], &ops[..], &reasons[..]] {
        let mut seen = BTreeSet::new();
        for label in group {
            assert!(!label.is_empty());
            assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
            assert!(seen.insert(*label), "duplicate label {label}");
        }
    }
}
