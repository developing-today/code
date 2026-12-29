//! Property-based audit tests for `id_sync::federation::slices::b31_peer_classes`.
//!
//! Covers direction-check precedence, unknown/out-of-window restrictive
//! defaults, universal gate-evidence enforcement across all classes,
//! directional class/operation matrix completeness, and non-grantable
//! authority operations.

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

fn arb_operations_set() -> impl Strategy<Value = BTreeSet<Operation>> {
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
        peer_id: "peer-audit".to_owned(),
        class,
        operations,
        relay_granted,
        scope: "scope-audit".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

const fn opposite(dir: Direction) -> Direction {
    match dir {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn wrong_direction_always_precedes_all_other_policy_checks(
        has_policy in any::<bool>(),
        class in arb_peer_class(),
        ops in arb_operations_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
        op in arb_operation(),
    ) {
        let policy = make_policy(class, ops, relay_granted, None, None);
        let opt_policy = if has_policy { Some(&policy) } else { None };
        let verdict = decide(opt_policy, op, opposite(op.direction()), &gate, now);
        prop_assert_eq!(verdict, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!verdict.is_allowed());
        prop_assert_eq!(verdict.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn unknown_peer_and_out_of_window_policies_always_deny_as_unknown_peer(
        class in arb_peer_class(),
        ops in arb_operations_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate_evidence(),
        op in arb_operation(),
        from in 10u64..10_000u64,
        span in 1u64..10_000u64,
    ) {
        let dir = op.direction();
        let none_verdict = decide(None, op, dir, &gate, from);
        prop_assert_eq!(none_verdict, Decision::Deny(DenyReason::UnknownPeer));

        let explicit_unknown = make_policy(PeerClass::Unknown, ops.clone(), relay_granted, None, None);
        prop_assert_eq!(
            decide(Some(&explicit_unknown), op, dir, &gate, from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        let until = from + span;
        let windowed = make_policy(class, ops.clone(), relay_granted, Some(from), Some(until));
        prop_assert!(!windowed.in_force_at(from - 1));
        prop_assert!(windowed.in_force_at(from));
        prop_assert!(!windowed.in_force_at(until));
        prop_assert_eq!(
            decide(Some(&windowed), op, dir, &gate, from - 1),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&windowed), op, dir, &gate, until),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        let inverted = make_policy(class, ops, relay_granted, Some(until), Some(from));
        prop_assert!(!inverted.in_force_at(from));
        prop_assert!(!inverted.in_force_at(until));
        prop_assert_eq!(
            decide(Some(&inverted), op, dir, &gate, from),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn gate_evidence_invariants_and_never_waived_for_accept_data(
        class in arb_peer_class(),
        ops in arb_operations_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);

        let policy = make_policy(class, ops.clone(), relay_granted, None, None);
        let verdict = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);

        if !gate.passed() {
            prop_assert!(!verdict.is_allowed());
            if matches!(class, PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom)
                && ops.contains(&Operation::AcceptData)
            {
                prop_assert_eq!(verdict, Decision::Deny(DenyReason::GateNotPassed));
            }
        }
    }

    #[test]
    fn directional_class_matrix_matches_exact_policy_specification(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        ops in arb_operations_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, ops.clone(), relay_granted, None, None);

        // AcceptData
        let accept = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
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
        prop_assert_eq!(accept, expected_accept);

        // SendData
        let send = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, now);
        let expected_send = match class {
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
        };
        prop_assert_eq!(send, expected_send);

        // QueryRelay
        let relay = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
        let expected_relay = if class == PeerClass::AcceptSignedFrom {
            Decision::Deny(DenyReason::ClassForbids)
        } else if relay_granted {
            Decision::Allow
        } else {
            Decision::Deny(DenyReason::NotGrantedByClass)
        };
        prop_assert_eq!(relay, expected_relay);
    }

    #[test]
    fn completeness_authority_and_cross_tenant_are_never_granted_by_any_class(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        ops in arb_operations_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
        op in prop_oneof![
            Just(Operation::CompletenessAuthority),
            Just(Operation::CrossTenantAccess),
        ],
    ) {
        let policy = make_policy(class, ops, relay_granted, None, None);
        let verdict = decide(Some(&policy), op, op.direction(), &gate, now);
        prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotGrantedByClass));
        prop_assert!(!verdict.is_allowed());
        prop_assert_eq!(verdict.deny_reason(), Some(DenyReason::NotGrantedByClass));
    }
}

#[test]
fn enum_labels_are_non_empty_lowercase_snake_case() {
    let labels = [
        PeerClass::FullyTrusted.as_str(),
        PeerClass::SendOnly.as_str(),
        PeerClass::AcceptSignedFrom.as_str(),
        PeerClass::Unknown.as_str(),
        Operation::AcceptData.as_str(),
        Operation::SendData.as_str(),
        Operation::QueryRelay.as_str(),
        Operation::CompletenessAuthority.as_str(),
        Operation::CrossTenantAccess.as_str(),
        DenyReason::UnknownPeer.as_str(),
        DenyReason::NotConfigured.as_str(),
        DenyReason::ClassForbids.as_str(),
        DenyReason::GateNotPassed.as_str(),
        DenyReason::NotGrantedByClass.as_str(),
        DenyReason::WrongDirection.as_str(),
    ];
    for label in labels {
        assert!(!label.is_empty());
        assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
    }
}
