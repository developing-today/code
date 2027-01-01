//! Property-based tests for `id_sync::federation::slices::b31_peer_classes` (Run 220 audit).
//!
//! Covers:
//! - Precedence hierarchy in `decide`: wrong direction beats everything,
//!   missing/expired/unknown policy beats class and gate checks, and
//!   `CompletenessAuthority` / `CrossTenantAccess` are never allowed for any
//!   in-force known peer.
//! - `GateEvidence` invariants: `passed() == (failed_count() == 0)` and
//!   `failed_count() <= 4` across all 16 boolean combinations.
//! - `PeerPolicy::in_force_at` half-open `[valid_from, expires_at)` boundary
//!   semantics including inverted windows (`valid_from >= expires_at`).
//! - Non-waivable inbound gate for `AcceptData` (even for `FullyTrusted`),
//!   gate-independence for outbound `SendData`, and class-before-grant
//!   precedence for `QueryRelay`.
//! - Stable `as_str()` label non-emptiness and uniqueness across `PeerClass`,
//!   `Operation`, and `DenyReason`.
//!
//! Refs #10186, #9110, #4406.

use std::collections::{BTreeSet, HashSet};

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

fn policy_strategy() -> impl Strategy<Value = PeerPolicy> {
    (
        "[a-z0-9_-]{1,12}",
        peer_class_strategy(),
        ops_set_strategy(),
        any::<bool>(),
        "[a-z0-9_/:.-]{1,16}",
        any::<u64>(),
        prop::option::of(0u64..=10_000u64),
        prop::option::of(0u64..=10_000u64),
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

#[test]
fn enum_labels_are_non_empty_and_unique() {
    let classes = [
        PeerClass::FullyTrusted,
        PeerClass::SendOnly,
        PeerClass::AcceptSignedFrom,
        PeerClass::Unknown,
    ];
    let class_labels: HashSet<&str> = classes.iter().map(|c| c.as_str()).collect();
    assert_eq!(class_labels.len(), classes.len());
    assert!(class_labels.iter().all(|s| !s.is_empty()));

    let ops = [
        Operation::AcceptData,
        Operation::SendData,
        Operation::QueryRelay,
        Operation::CompletenessAuthority,
        Operation::CrossTenantAccess,
    ];
    let op_labels: HashSet<&str> = ops.iter().map(|o| o.as_str()).collect();
    assert_eq!(op_labels.len(), ops.len());
    assert!(op_labels.iter().all(|s| !s.is_empty()));

    let reasons = [
        DenyReason::UnknownPeer,
        DenyReason::NotConfigured,
        DenyReason::ClassForbids,
        DenyReason::GateNotPassed,
        DenyReason::NotGrantedByClass,
        DenyReason::WrongDirection,
    ];
    let reason_labels: HashSet<&str> = reasons.iter().map(|r| r.as_str()).collect();
    assert_eq!(reason_labels.len(), reasons.len());
    assert!(reason_labels.iter().all(|s| !s.is_empty()));
}

proptest! {
    #[test]
    fn gate_evidence_passed_and_failed_count_consistent(gate in gate_strategy()) {
        let manual_failed = usize::from(!gate.signature_valid)
            + usize::from(!gate.signer_authorized)
            + usize::from(!gate.semantically_valid)
            + usize::from(!gate.scope_authorized);
        prop_assert_eq!(gate.failed_count(), manual_failed);
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        if gate.passed() {
            prop_assert_eq!(gate, GateEvidence::all_pass());
        }
    }

    #[test]
    fn policy_in_force_at_half_open_and_inverted_windows(
        mut policy in policy_strategy(),
        valid_from in prop::option::of(0u64..=10_000u64),
        expires_at in prop::option::of(0u64..=10_000u64),
        now in 0u64..=10_000u64,
    ) {
        policy.valid_from = valid_from;
        policy.expires_at = expires_at;
        let expected = valid_from.is_none_or(|f| now >= f) && expires_at.is_none_or(|u| now < u);
        prop_assert_eq!(policy.in_force_at(now), expected);

        if let (Some(f), Some(u)) = (valid_from, expires_at)
            && f >= u
        {
            prop_assert!(!policy.in_force_at(now));
        }
    }

    #[test]
    fn wrong_direction_always_precedes_all_other_checks(
        policy in prop::option::of(policy_strategy()),
        op in operation_strategy(),
        gate in gate_strategy(),
        now in 0u64..=10_000u64,
    ) {
        let wrong_dir = match op.direction() {
            Direction::Inbound => Direction::Outbound,
            Direction::Outbound => Direction::Inbound,
        };
        let decision = decide(policy.as_ref(), op, wrong_dir, &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn missing_expired_or_unknown_policy_denies_as_unknown_peer(
        policy in prop::option::of(policy_strategy()),
        op in operation_strategy(),
        gate in gate_strategy(),
        now in 0u64..=10_000u64,
    ) {
        let effective_unknown = match &policy {
            None => true,
            Some(p) => !p.in_force_at(now) || p.class == PeerClass::Unknown,
        };
        if effective_unknown {
            let decision = decide(policy.as_ref(), op, op.direction(), &gate, now);
            prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer));
        }
    }

    #[test]
    fn accept_data_never_waives_gate_and_send_data_ignores_gate(
        mut policy in policy_strategy(),
        gate_a in gate_strategy(),
        gate_b in gate_strategy(),
        now in 0u64..=10_000u64,
    ) {
        policy.valid_from = None;
        policy.expires_at = None;
        prop_assume!(policy.class != PeerClass::Unknown);

        // Inbound AcceptData: never allowed when gate fails, even for FullyTrusted.
        if !gate_a.passed() {
            let d = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate_a, now);
            prop_assert!(!d.is_allowed());
            if policy.class == PeerClass::SendOnly {
                prop_assert_eq!(d, Decision::Deny(DenyReason::ClassForbids));
            } else if !policy.operations.contains(&Operation::AcceptData) {
                prop_assert_eq!(d, Decision::Deny(DenyReason::NotConfigured));
            } else {
                prop_assert_eq!(d, Decision::Deny(DenyReason::GateNotPassed));
            }
        }

        // Outbound SendData: verdict is completely independent of GateEvidence.
        let send_a = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate_a, now);
        let send_b = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate_b, now);
        prop_assert_eq!(send_a, send_b);
    }

    #[test]
    fn query_relay_and_non_class_operations_follow_matrix(
        mut policy in policy_strategy(),
        gate in gate_strategy(),
        now in 0u64..=10_000u64,
    ) {
        policy.valid_from = None;
        policy.expires_at = None;
        prop_assume!(policy.class != PeerClass::Unknown);

        // QueryRelay: AcceptSignedFrom forbids outbound even when relay_granted is true.
        let relay = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
        match policy.class {
            PeerClass::AcceptSignedFrom => {
                prop_assert_eq!(relay, Decision::Deny(DenyReason::ClassForbids));
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if policy.relay_granted {
                    prop_assert_eq!(relay, Decision::Allow);
                } else {
                    prop_assert_eq!(relay, Decision::Deny(DenyReason::NotGrantedByClass));
                }
            }
            PeerClass::Unknown => unreachable!(),
        }

        // CompletenessAuthority and CrossTenantAccess are never granted by any class.
        for op in [Operation::CompletenessAuthority, Operation::CrossTenantAccess] {
            let d = decide(Some(&policy), op, op.direction(), &gate, now);
            prop_assert_eq!(d, Decision::Deny(DenyReason::NotGrantedByClass));
        }
    }

    #[test]
    fn decision_accessors_are_consistent_for_all_inputs(
        policy in prop::option::of(policy_strategy()),
        op in operation_strategy(),
        dir in direction_strategy(),
        gate in gate_strategy(),
        now in 0u64..=10_000u64,
    ) {
        let d = decide(policy.as_ref(), op, dir, &gate, now);
        prop_assert_eq!(d.is_allowed(), d.deny_reason().is_none());
    }
}
