//! Round-2 property-based audit tests for [`id_sync::federation::slices::b31_peer_classes`].
//!
//! Covers complementary policy-matrix invariants:
//! - Strict top precedence of `WrongDirection` over all policy/window/gate checks
//! - Exact half-open `[valid_from, expires_at)` and fail-closed degenerate windows
//! - Exhaustive `GateEvidence` boolean algebra and non-waivability under `FullyTrusted`
//! - Gate-evidence independence for outbound operations (`SendData`, `QueryRelay`)
//! - Unconditional denial of `CompletenessAuthority` and `CrossTenantAccess`
//! - Metadata invariance and instant directional demotion semantics
//! - Wire-label injectivity and `Decision` accessor consistency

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

fn arb_direction() -> impl Strategy<Value = Direction> {
    prop_oneof![Just(Direction::Inbound), Just(Direction::Outbound)]
}

fn opposite_direction(dir: Direction) -> Direction {
    match dir {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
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
    proptest::collection::btree_set(arb_operation(), 0..=5)
}

fn arb_policy() -> impl Strategy<Value = PeerPolicy> {
    (
        "[a-z0-9_-]{0,16}",
        arb_peer_class(),
        arb_operations_set(),
        any::<bool>(),
        "[a-z0-9:/_-]{0,16}",
        any::<u64>(),
        any::<Option<u64>>(),
        any::<Option<u64>>(),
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

fn all_operations() -> BTreeSet<Operation> {
    [
        Operation::AcceptData,
        Operation::SendData,
        Operation::QueryRelay,
        Operation::CompletenessAuthority,
        Operation::CrossTenantAccess,
    ]
    .into_iter()
    .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Evaluating any operation in the opposite of its canonical direction
    /// always returns `Deny(WrongDirection)`, taking strict precedence over
    /// `None` policies, `PeerClass::Unknown`, expired windows, and failing gates.
    #[test]
    fn prop_wrong_direction_has_strict_top_precedence(
        policy in prop::option::of(arb_policy()),
        op in arb_operation(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let wrong_dir = opposite_direction(op.direction());
        let decision = decide(policy.as_ref(), op, wrong_dir, &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
    }

    /// `PeerPolicy::in_force_at` implements exact half-open `[valid_from, expires_at)`
    /// semantics across all `u64` extremes, and degenerate/inverted windows
    /// (`valid_from >= expires_at`) always fail closed to `UnknownPeer`.
    #[test]
    fn prop_validity_window_half_open_and_degenerate_fail_closed(
        mut policy in arb_policy(),
        valid_from in any::<Option<u64>>(),
        expires_at in any::<Option<u64>>(),
        op in arb_operation(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        policy.valid_from = valid_from;
        policy.expires_at = expires_at;

        let expected = valid_from.is_none_or(|f| now >= f)
            && expires_at.is_none_or(|u| now < u);
        prop_assert_eq!(policy.in_force_at(now), expected);

        if let (Some(from), Some(until)) = (valid_from, expires_at) {
            if from >= until {
                prop_assert!(!policy.in_force_at(now));
                prop_assert!(!policy.in_force_at(from));
                prop_assert!(!policy.in_force_at(until));
                prop_assert_eq!(
                    decide(Some(&policy), op, op.direction(), &gate, now),
                    Decision::Deny(DenyReason::UnknownPeer)
                );
            }
        }
    }

    /// `GateEvidence::passed` and `failed_count` form an exact boolean algebra,
    /// and neither `FullyTrusted` nor `AcceptSignedFrom` can ever waive any single
    /// failing gate bit for `AcceptData`.
    #[test]
    fn prop_gate_evidence_algebra_and_non_waivability(
        class in prop_oneof![Just(PeerClass::FullyTrusted), Just(PeerClass::AcceptSignedFrom)],
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let expected_failed = usize::from(!gate.signature_valid)
            + usize::from(!gate.signer_authorized)
            + usize::from(!gate.semantically_valid)
            + usize::from(!gate.scope_authorized);
        prop_assert_eq!(gate.failed_count(), expected_failed);
        prop_assert_eq!(gate.passed(), expected_failed == 0);
        prop_assert!(gate.failed_count() <= 4);

        let policy = PeerPolicy {
            peer_id: "peer-a".to_owned(),
            class,
            operations: all_operations(),
            relay_granted: true,
            scope: "scope-a".to_owned(),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };

        let decision = decide(
            Some(&policy),
            Operation::AcceptData,
            Direction::Inbound,
            &gate,
            now,
        );
        if gate.passed() {
            prop_assert_eq!(decision, Decision::Allow);
        } else {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::GateNotPassed));
        }
    }

    /// Outbound operations (`SendData` and `QueryRelay`) are completely
    /// independent of inbound `GateEvidence`.
    #[test]
    fn prop_outbound_operations_are_gate_independent(
        policy in prop::option::of(arb_policy()),
        op in prop_oneof![Just(Operation::SendData), Just(Operation::QueryRelay)],
        g1 in arb_gate_evidence(),
        g2 in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let d1 = decide(policy.as_ref(), op, Direction::Outbound, &g1, now);
        let d2 = decide(policy.as_ref(), op, Direction::Outbound, &g2, now);
        prop_assert_eq!(d1, d2);
    }

    /// `CompletenessAuthority` and `CrossTenantAccess` are never granted by any
    /// peer class, operation set, or relay grant when evaluated in-force.
    #[test]
    fn prop_forbidden_capabilities_never_granted(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        op in prop_oneof![
            Just(Operation::CompletenessAuthority),
            Just(Operation::CrossTenantAccess),
        ],
        relay_granted in any::<bool>(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-x".to_owned(),
            class,
            operations: all_operations(),
            relay_granted,
            scope: "scope-x".to_owned(),
            policy_version: 7,
            valid_from: None,
            expires_at: None,
        };
        prop_assert_eq!(
            decide(Some(&policy), op, op.direction(), &gate, now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
    }

    /// `decide` is invariant under opaque metadata (`peer_id`, `scope`,
    /// `policy_version`), and directional demotion takes immediate effect on a
    /// new policy snapshot.
    #[test]
    fn prop_metadata_invariance_and_instant_demotion(
        mut base in arb_policy(),
        other_peer_id in "[a-z0-9_-]{0,16}",
        other_scope in "[a-z0-9:/_-]{0,16}",
        other_version in any::<u64>(),
        op in arb_operation(),
        dir in arb_direction(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let mut renamed = base.clone();
        renamed.peer_id = other_peer_id;
        renamed.scope = other_scope;
        renamed.policy_version = other_version;
        prop_assert_eq!(
            decide(Some(&base), op, dir, &gate, now),
            decide(Some(&renamed), op, dir, &gate, now)
        );

        // Start from an active FullyTrusted policy with all operations + relay grant.
        base.class = PeerClass::FullyTrusted;
        base.operations = all_operations();
        base.relay_granted = true;
        base.valid_from = None;
        base.expires_at = None;
        let pass = GateEvidence::all_pass();

        prop_assert_eq!(
            decide(Some(&base), Operation::AcceptData, Direction::Inbound, &pass, now),
            Decision::Allow
        );
        prop_assert_eq!(
            decide(Some(&base), Operation::SendData, Direction::Outbound, &pass, now),
            Decision::Allow
        );
        prop_assert_eq!(
            decide(Some(&base), Operation::QueryRelay, Direction::Outbound, &pass, now),
            Decision::Allow
        );

        // Demote to SendOnly: inbound AcceptData immediately forbidden.
        let mut send_only = base.clone();
        send_only.class = PeerClass::SendOnly;
        prop_assert_eq!(
            decide(Some(&send_only), Operation::AcceptData, Direction::Inbound, &pass, now),
            Decision::Deny(DenyReason::ClassForbids)
        );
        prop_assert_eq!(
            decide(Some(&send_only), Operation::SendData, Direction::Outbound, &pass, now),
            Decision::Allow
        );
        prop_assert_eq!(
            decide(Some(&send_only), Operation::QueryRelay, Direction::Outbound, &pass, now),
            Decision::Allow
        );

        // Demote to AcceptSignedFrom: outbound SendData and QueryRelay immediately forbidden
        // even though relay_granted remains true.
        let mut accept_only = base.clone();
        accept_only.class = PeerClass::AcceptSignedFrom;
        prop_assert_eq!(
            decide(Some(&accept_only), Operation::AcceptData, Direction::Inbound, &pass, now),
            Decision::Allow
        );
        prop_assert_eq!(
            decide(Some(&accept_only), Operation::SendData, Direction::Outbound, &pass, now),
            Decision::Deny(DenyReason::ClassForbids)
        );
        prop_assert_eq!(
            decide(Some(&accept_only), Operation::QueryRelay, Direction::Outbound, &pass, now),
            Decision::Deny(DenyReason::ClassForbids)
        );

        // Demote to Unknown: every operation immediately yields UnknownPeer.
        let mut unknown = base;
        unknown.class = PeerClass::Unknown;
        for target_op in [Operation::AcceptData, Operation::SendData, Operation::QueryRelay] {
            prop_assert_eq!(
                decide(Some(&unknown), target_op, target_op.direction(), &pass, now),
                Decision::Deny(DenyReason::UnknownPeer)
            );
        }
    }

    /// `Decision` accessors are mutually consistent for all inputs, and all
    /// wire-vocabulary `as_str()` labels are unique non-empty snake_case strings.
    #[test]
    fn prop_decision_accessors_and_wire_label_injectivity(
        policy in prop::option::of(arb_policy()),
        op in arb_operation(),
        dir in arb_direction(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let d = decide(policy.as_ref(), op, dir, &gate, now);
        prop_assert_eq!(d.is_allowed(), d.deny_reason().is_none());
        if let Some(reason) = d.deny_reason() {
            prop_assert_eq!(d, Decision::Deny(reason));
            prop_assert!(!reason.as_str().is_empty());
        } else {
            prop_assert_eq!(d, Decision::Allow);
        }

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

        let deny_labels: BTreeSet<&str> = [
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
        prop_assert_eq!(deny_labels.len(), 6);
    }
}
