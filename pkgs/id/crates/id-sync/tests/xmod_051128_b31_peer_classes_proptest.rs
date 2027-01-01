//! Property-based integration tests for `id_sync::federation::slices::b31_peer_classes`.
//!
//! Covers direction-check precedence over unknown/expired policies, half-open
//! and inverted `PeerPolicy::in_force_at` windows, `GateEvidence` invariants,
//! exact `AcceptData` denial precedence (never waiving the gate for
//! `FullyTrusted`), `SendData`/`QueryRelay`/`CompletenessAuthority`/
//! `CrossTenantAccess` matrix laws, and `as_str` label uniqueness.
//!
//! Refs #10186.

#![forbid(unsafe_code)]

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

fn active_class_strategy() -> impl Strategy<Value = PeerClass> {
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

fn operations_set_strategy() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(operation_strategy(), 0..=5)
}

fn opposite(dir: Direction) -> Direction {
    match dir {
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
) -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-1".to_owned(),
        class,
        operations,
        relay_granted,
        scope: "scope-a".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn prop_wrong_direction_always_precedes_unknown_and_expired_policy(
        has_policy in any::<bool>(),
        class in peer_class_strategy(),
        ops in operations_set_strategy(),
        relay in any::<bool>(),
        valid_from in prop::option::of(any::<u64>()),
        expires_at in prop::option::of(any::<u64>()),
        op in operation_strategy(),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        let pol = make_policy(class, ops, relay, valid_from, expires_at);
        let opt = if has_policy { Some(&pol) } else { None };
        let verdict = decide(opt, op, opposite(op.direction()), &gate, now);

        prop_assert_eq!(verdict, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!verdict.is_allowed());
        prop_assert_eq!(verdict.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn prop_in_force_at_half_open_and_inverted_window_never_active(
        class in active_class_strategy(),
        ops in operations_set_strategy(),
        relay in any::<bool>(),
        valid_from in prop::option::of(any::<u64>()),
        expires_at in prop::option::of(any::<u64>()),
        op in operation_strategy(),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        let pol = make_policy(class, ops, relay, valid_from, expires_at);
        let expected_active = valid_from.is_none_or(|from| now >= from)
            && expires_at.is_none_or(|until| now < until);

        prop_assert_eq!(pol.in_force_at(now), expected_active);

        if let (Some(from), Some(until)) = (valid_from, expires_at)
            && from >= until
        {
            prop_assert!(!pol.in_force_at(now));
        }

        if !expected_active {
            let verdict = decide(Some(&pol), op, op.direction(), &gate, now);
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::UnknownPeer));
        }
    }

    #[test]
    fn prop_gate_evidence_passed_and_failed_count_bijection(gate in gate_strategy()) {
        let expected_failed = usize::from(!gate.signature_valid)
            + usize::from(!gate.signer_authorized)
            + usize::from(!gate.semantically_valid)
            + usize::from(!gate.scope_authorized);

        prop_assert_eq!(gate.failed_count(), expected_failed);
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), expected_failed == 0);

        prop_assert!(GateEvidence::all_pass().passed());
        prop_assert_eq!(GateEvidence::all_pass().failed_count(), 0);
        prop_assert!(!GateEvidence::default().passed());
        prop_assert_eq!(GateEvidence::default().failed_count(), 4);
    }

    #[test]
    fn prop_accept_data_denial_precedence_and_no_bypass(
        class in active_class_strategy(),
        ops in operations_set_strategy(),
        relay in any::<bool>(),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        let pol = make_policy(class, ops.clone(), relay, None, None);
        let verdict = decide(Some(&pol), Operation::AcceptData, Direction::Inbound, &gate, now);

        let expected = match class {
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
        prop_assert_eq!(verdict, expected);
    }

    #[test]
    fn prop_outbound_send_query_relay_and_never_granted_matrix(
        class in active_class_strategy(),
        ops in operations_set_strategy(),
        relay in any::<bool>(),
        gate_a in gate_strategy(),
        gate_b in gate_strategy(),
        now in any::<u64>(),
    ) {
        let pol = make_policy(class, ops.clone(), relay, None, None);

        // SendData ignores GateEvidence.
        let send_a = decide(Some(&pol), Operation::SendData, Direction::Outbound, &gate_a, now);
        let send_b = decide(Some(&pol), Operation::SendData, Direction::Outbound, &gate_b, now);
        prop_assert_eq!(send_a, send_b);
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
        prop_assert_eq!(send_a, expected_send);

        // QueryRelay ignores policy.operations and GateEvidence.
        let relay_a = decide(Some(&pol), Operation::QueryRelay, Direction::Outbound, &gate_a, now);
        let relay_b = decide(Some(&pol), Operation::QueryRelay, Direction::Outbound, &gate_b, now);
        prop_assert_eq!(relay_a, relay_b);
        let expected_relay = if class == PeerClass::AcceptSignedFrom {
            Decision::Deny(DenyReason::ClassForbids)
        } else if relay {
            Decision::Allow
        } else {
            Decision::Deny(DenyReason::NotGrantedByClass)
        };
        prop_assert_eq!(relay_a, expected_relay);

        // CompletenessAuthority and CrossTenantAccess are never granted by class.
        prop_assert_eq!(
            decide(Some(&pol), Operation::CompletenessAuthority, Direction::Inbound, &gate_a, now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
        prop_assert_eq!(
            decide(Some(&pol), Operation::CrossTenantAccess, Direction::Inbound, &gate_a, now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
    }

    #[test]
    fn prop_label_uniqueness_and_decision_accessors(
        class in peer_class_strategy(),
        ops in operations_set_strategy(),
        relay in any::<bool>(),
        op in operation_strategy(),
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        let class_labels: BTreeSet<&str> = [
            PeerClass::FullyTrusted,
            PeerClass::SendOnly,
            PeerClass::AcceptSignedFrom,
            PeerClass::Unknown,
        ]
        .into_iter()
        .map(PeerClass::as_str)
        .collect();
        prop_assert_eq!(class_labels.len(), 4);

        let op_labels: BTreeSet<&str> = [
            Operation::AcceptData,
            Operation::SendData,
            Operation::QueryRelay,
            Operation::CompletenessAuthority,
            Operation::CrossTenantAccess,
        ]
        .into_iter()
        .map(Operation::as_str)
        .collect();
        prop_assert_eq!(op_labels.len(), 5);

        let reason_labels: BTreeSet<&str> = [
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
        prop_assert_eq!(reason_labels.len(), 6);

        let pol = make_policy(class, ops, relay, None, None);
        let verdict = decide(Some(&pol), op, op.direction(), &gate, now);
        prop_assert_eq!(verdict.is_allowed(), verdict.deny_reason().is_none());
        if let Some(reason) = verdict.deny_reason() {
            prop_assert!(!reason.as_str().is_empty());
        }
    }
}
