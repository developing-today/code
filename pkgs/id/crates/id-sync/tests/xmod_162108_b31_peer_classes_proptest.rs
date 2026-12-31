//! Property-based integration tests for `id_sync::federation::slices::b31_peer_classes`.
//!
//! Verifies direction-mismatch precedence, unknown/out-of-window defaults,
//! half-open `[valid_from, expires_at)` validity boundaries, never-granted
//! operations (`CompletenessAuthority`, `CrossTenantAccess`), `QueryRelay`
//! class-before-grant precedence, `AcceptData`/`SendData` gate and configuration
//! invariants, and `GateEvidence`/`Decision`/label helper invariants.
//!
//! Refs #10186.

#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashSet};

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

fn arb_ops_set() -> impl Strategy<Value = BTreeSet<Operation>> {
    proptest::collection::btree_set(arb_operation(), 0..=5)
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
        peer_id: "peer-162108".to_owned(),
        class,
        operations,
        relay_granted,
        scope: "scope-default".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #[test]
    fn direction_mismatch_precedes_all_other_denials(
        has_policy in any::<bool>(),
        class in arb_peer_class(),
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        valid_from in prop::option::of(0u64..=1_000),
        expires_at in prop::option::of(0u64..=1_000),
        op in arb_operation(),
        gate in arb_gate(),
        now in 0u64..=1_200,
    ) {
        let policy = has_policy.then(|| make_policy(class, ops, relay_granted, valid_from, expires_at));
        let verdict = decide(policy.as_ref(), op, opposite(op.direction()), &gate, now);
        prop_assert_eq!(verdict, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!verdict.is_allowed());
        prop_assert_eq!(verdict.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn unknown_or_out_of_window_policy_always_denies_unknown_peer(
        class in arb_peer_class(),
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        from in 10u64..=500,
        span in 1u64..=500,
        op in arb_operation(),
        gate in arb_gate(),
    ) {
        let until = from + span;
        let bounded = make_policy(class, ops.clone(), relay_granted, Some(from), Some(until));

        // Half-open [from, until) boundary checks.
        prop_assert!(!bounded.in_force_at(from - 1));
        prop_assert!(bounded.in_force_at(from));
        prop_assert!(bounded.in_force_at(until - 1));
        prop_assert!(!bounded.in_force_at(until));

        // No policy at all -> UnknownPeer.
        prop_assert_eq!(
            decide(None, op, op.direction(), &gate, from),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        // Before valid_from -> UnknownPeer.
        prop_assert_eq!(
            decide(Some(&bounded), op, op.direction(), &gate, from - 1),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        // At or after expires_at -> UnknownPeer.
        prop_assert_eq!(
            decide(Some(&bounded), op, op.direction(), &gate, until),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        // Explicit PeerClass::Unknown inside window -> UnknownPeer.
        let explicit_unknown = make_policy(
            PeerClass::Unknown,
            ops,
            relay_granted,
            Some(from),
            Some(until),
        );
        prop_assert_eq!(
            decide(Some(&explicit_unknown), op, op.direction(), &gate, from),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn never_granted_operations_and_relay_class_precedence(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in 100u64..=900,
    ) {
        let policy = make_policy(class, ops, relay_granted, Some(0), Some(1_000));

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

        // QueryRelay: AcceptSignedFrom is always ClassForbids even with relay_granted=true.
        let relay_verdict = decide(
            Some(&policy),
            Operation::QueryRelay,
            Direction::Outbound,
            &gate,
            now,
        );
        let expected_relay = match class {
            PeerClass::AcceptSignedFrom => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if relay_granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotGrantedByClass)
                }
            }
            PeerClass::Unknown => Decision::Deny(DenyReason::UnknownPeer),
        };
        prop_assert_eq!(relay_verdict, expected_relay);
    }

    #[test]
    fn accept_data_and_send_data_full_precedence_matrix(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in 100u64..=900,
    ) {
        let policy = make_policy(class, ops.clone(), relay_granted, Some(0), Some(1_000));

        let accept_verdict = decide(
            Some(&policy),
            Operation::AcceptData,
            Direction::Inbound,
            &gate,
            now,
        );
        let expected_accept = match class {
            PeerClass::SendOnly => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                if !ops.contains(&Operation::AcceptData) {
                    Decision::Deny(DenyReason::NotConfigured)
                } else if !gate.passed() {
                    Decision::Deny(DenyReason::GateNotPassed)
                } else {
                    Decision::Allow
                }
            }
            PeerClass::Unknown => Decision::Deny(DenyReason::UnknownPeer),
        };
        prop_assert_eq!(accept_verdict, expected_accept);
        prop_assert_eq!(accept_verdict.is_allowed(), accept_verdict.deny_reason().is_none());

        let send_verdict = decide(
            Some(&policy),
            Operation::SendData,
            Direction::Outbound,
            &gate,
            now,
        );
        let expected_send = match class {
            PeerClass::AcceptSignedFrom => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if ops.contains(&Operation::SendData) {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotConfigured)
                }
            }
            PeerClass::Unknown => Decision::Deny(DenyReason::UnknownPeer),
        };
        prop_assert_eq!(send_verdict, expected_send);
        prop_assert_eq!(send_verdict.is_allowed(), send_verdict.deny_reason().is_none());
    }

    #[test]
    fn gate_evidence_failed_count_matches_passed(gate in arb_gate()) {
        let failed = gate.failed_count();
        prop_assert!(failed <= 4);
        prop_assert_eq!(gate.passed(), failed == 0);
        prop_assert_eq!(GateEvidence::all_pass().failed_count(), 0);
        prop_assert!(GateEvidence::all_pass().passed());
        prop_assert_eq!(GateEvidence::default().failed_count(), 4);
        prop_assert!(!GateEvidence::default().passed());
    }
}

#[test]
fn enum_labels_are_unique_non_empty_snake_case() {
    let class_labels: HashSet<&str> = [
        PeerClass::FullyTrusted,
        PeerClass::SendOnly,
        PeerClass::AcceptSignedFrom,
        PeerClass::Unknown,
    ]
    .into_iter()
    .map(PeerClass::as_str)
    .collect();
    assert_eq!(class_labels.len(), 4);

    let op_labels: HashSet<&str> = [
        Operation::AcceptData,
        Operation::SendData,
        Operation::QueryRelay,
        Operation::CompletenessAuthority,
        Operation::CrossTenantAccess,
    ]
    .into_iter()
    .map(Operation::as_str)
    .collect();
    assert_eq!(op_labels.len(), 5);

    let deny_labels: HashSet<&str> = [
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
    assert_eq!(deny_labels.len(), 6);

    for label in class_labels
        .into_iter()
        .chain(op_labels)
        .chain(deny_labels)
    {
        assert!(!label.is_empty());
        assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
    }
}
