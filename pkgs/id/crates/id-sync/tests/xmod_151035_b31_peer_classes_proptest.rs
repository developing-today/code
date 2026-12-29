//! Property-based tests for `id_sync::federation::slices::b31_peer_classes`
//! (directional peer-class policy matrix, validity windows, gate non-waiver,
//! and unknown-peer defaults; Refs #10186, #4406).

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

fn opposite_direction(dir: Direction) -> Direction {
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
        peer_id: String::from("peer-b31"),
        class,
        operations,
        relay_granted,
        scope: String::from("scope-main"),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// Evaluating any operation in the opposite of its intrinsic direction
    /// always returns `Deny(WrongDirection)`, preceding unknown-peer, class,
    /// configuration, and gate checks.
    #[test]
    fn prop_wrong_direction_takes_precedence_over_all_other_inputs(
        has_policy in any::<bool>(),
        class in arb_peer_class(),
        operations in arb_operations_set(),
        relay_granted in any::<bool>(),
        operation in arb_operation(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, operations, relay_granted, None, None);
        let opt_policy = if has_policy { Some(&policy) } else { None };
        let wrong_dir = opposite_direction(operation.direction());
        let verdict = decide(opt_policy, operation, wrong_dir, &gate, now);
        prop_assert_eq!(verdict, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!verdict.is_allowed());
        prop_assert_eq!(verdict.deny_reason(), Some(DenyReason::WrongDirection));
    }

    /// Absent policies, explicit `PeerClass::Unknown` policies, and policies
    /// outside their validity window always fail closed with `UnknownPeer`.
    #[test]
    fn prop_unknown_peer_and_out_of_window_policy_deny_unknown_peer(
        operation in arb_operation(),
        gate in arb_gate_evidence(),
        now in 1_u64..u64::MAX - 2,
    ) {
        let dir = operation.direction();

        // Missing policy.
        prop_assert_eq!(
            decide(None, operation, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Explicit Unknown class with maximally permissive fields.
        let unknown_policy = make_policy(PeerClass::Unknown, all_operations(), true, None, None);
        prop_assert_eq!(
            decide(Some(&unknown_policy), operation, dir, &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Not yet in force (now < valid_from).
        let future_policy = make_policy(
            PeerClass::FullyTrusted,
            all_operations(),
            true,
            Some(now + 1),
            None,
        );
        prop_assert!(!future_policy.in_force_at(now));
        prop_assert_eq!(
            decide(Some(&future_policy), operation, dir, &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Expired (now >= expires_at).
        let expired_policy = make_policy(
            PeerClass::FullyTrusted,
            all_operations(),
            true,
            None,
            Some(now),
        );
        prop_assert!(!expired_policy.in_force_at(now));
        prop_assert_eq!(
            decide(Some(&expired_policy), operation, dir, &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Inverted window (valid_from > expires_at) is never in force.
        let inverted_policy = make_policy(
            PeerClass::FullyTrusted,
            all_operations(),
            true,
            Some(now + 1),
            Some(now),
        );
        prop_assert!(!inverted_policy.in_force_at(now));
        prop_assert_eq!(
            decide(Some(&inverted_policy), operation, dir, &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    /// Inbound acceptance for `FullyTrusted` and `AcceptSignedFrom` never
    /// waives any gate check and requires `Operation::AcceptData` to be
    /// explicitly configured.
    #[test]
    fn prop_accept_data_never_waives_gate_even_for_fully_trusted(
        is_fully_trusted in any::<bool>(),
        include_accept in any::<bool>(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let class = if is_fully_trusted {
            PeerClass::FullyTrusted
        } else {
            PeerClass::AcceptSignedFrom
        };
        let mut ops = BTreeSet::new();
        if include_accept {
            ops.insert(Operation::AcceptData);
        }
        let policy = make_policy(class, ops, true, None, None);
        let verdict = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);

        if !include_accept {
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotConfigured));
        } else if !gate.passed() {
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::GateNotPassed));
        } else {
            prop_assert_eq!(verdict, Decision::Allow);
        }
    }

    /// Directional class isolation: `SendOnly` always rejects `AcceptData`
    /// with `ClassForbids`, and `AcceptSignedFrom` always rejects `SendData`
    /// and `QueryRelay` with `ClassForbids`.
    #[test]
    fn prop_directional_class_isolation_send_only_and_accept_signed_from(
        operations in arb_operations_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let send_only = make_policy(PeerClass::SendOnly, operations.clone(), relay_granted, None, None);
        prop_assert_eq!(
            decide(Some(&send_only), Operation::AcceptData, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::ClassForbids)
        );
        let expected_send = if operations.contains(&Operation::SendData) {
            Decision::Allow
        } else {
            Decision::Deny(DenyReason::NotConfigured)
        };
        prop_assert_eq!(
            decide(Some(&send_only), Operation::SendData, Direction::Outbound, &gate, now),
            expected_send
        );

        let accept_only = make_policy(
            PeerClass::AcceptSignedFrom,
            operations,
            relay_granted,
            None,
            None,
        );
        prop_assert_eq!(
            decide(Some(&accept_only), Operation::SendData, Direction::Outbound, &gate, now),
            Decision::Deny(DenyReason::ClassForbids)
        );
        prop_assert_eq!(
            decide(Some(&accept_only), Operation::QueryRelay, Direction::Outbound, &gate, now),
            Decision::Deny(DenyReason::ClassForbids)
        );
    }

    /// `QueryRelay` on outbound-capable classes (`FullyTrusted`, `SendOnly`)
    /// depends strictly on the separate `relay_granted` flag and is
    /// independent of `GateEvidence`.
    #[test]
    fn prop_query_relay_requires_explicit_grant_on_outbound_capable_classes(
        is_fully_trusted in any::<bool>(),
        operations in arb_operations_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let class = if is_fully_trusted {
            PeerClass::FullyTrusted
        } else {
            PeerClass::SendOnly
        };
        let policy = make_policy(class, operations, relay_granted, None, None);
        let verdict = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
        if relay_granted {
            prop_assert_eq!(verdict, Decision::Allow);
        } else {
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotGrantedByClass));
        }
    }

    /// No peer class ever grants `CompletenessAuthority` or
    /// `CrossTenantAccess`, regardless of configured operations, relay grant,
    /// or all-pass gate evidence.
    #[test]
    fn prop_completeness_and_cross_tenant_never_granted_by_any_class(
        class in arb_known_peer_class(),
        relay_granted in any::<bool>(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, all_operations(), relay_granted, None, None);
        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::CompletenessAuthority,
                Direction::Inbound,
                &gate,
                now
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::CrossTenantAccess,
                Direction::Inbound,
                &gate,
                now
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
    }

    /// `GateEvidence::passed()` is equivalent to `failed_count() == 0`,
    /// `failed_count()` is bounded by 4, and `Decision` helpers stay consistent
    /// with non-empty snake_case labels.
    #[test]
    fn prop_gate_evidence_and_decision_helpers_are_consistent(
        class in arb_peer_class(),
        operations in arb_operations_set(),
        relay_granted in any::<bool>(),
        operation in arb_operation(),
        gate in arb_gate_evidence(),
        now in any::<u64>(),
    ) {
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        prop_assert!(!class.as_str().is_empty());
        prop_assert!(!operation.as_str().is_empty());

        let policy = make_policy(class, operations, relay_granted, None, None);
        let verdict = decide(Some(&policy), operation, operation.direction(), &gate, now);
        prop_assert_eq!(verdict.is_allowed(), verdict.deny_reason().is_none());
        if let Some(reason) = verdict.deny_reason() {
            prop_assert!(!reason.as_str().is_empty());
            prop_assert!(reason
                .as_str()
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_'));
        }
    }

    /// `PeerPolicy::in_force_at` enforces exact half-open `[valid_from, expires_at)`
    /// boundary semantics.
    #[test]
    fn prop_policy_validity_window_half_open_boundaries(
        valid_from in 1_u64..1_000_000_u64,
        span in 1_u64..1_000_000_u64,
    ) {
        let expires_at = valid_from + span;
        let policy = make_policy(
            PeerClass::FullyTrusted,
            all_operations(),
            true,
            Some(valid_from),
            Some(expires_at),
        );
        prop_assert!(!policy.in_force_at(valid_from - 1));
        prop_assert!(policy.in_force_at(valid_from));
        prop_assert!(policy.in_force_at(expires_at - 1));
        prop_assert!(!policy.in_force_at(expires_at));
    }
}
