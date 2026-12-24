//! Property-based tests for [`id_sync::federation::slices::b31_peer_classes`].
//!
//! Covers direction enforcement, restrictive unknown/expired defaults,
//! non-waivable inbound gate checks across all classes (including
//! `FullyTrusted`), class-independent denial of `CompletenessAuthority` and
//! `CrossTenantAccess`, and explicit `relay_granted` requirements.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use proptest::prelude::*;

fn class_strategy() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::Unknown),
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

fn all_ops() -> BTreeSet<Operation> {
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
    /// Evaluating any operation in the opposite of `operation.direction()`
    /// always returns `Deny(WrongDirection)`, regardless of class or gate.
    #[test]
    fn wrong_direction_is_always_denied(
        class in class_strategy(),
        op in operation_strategy(),
        gate in gate_strategy(),
        relay_granted in any::<bool>(),
        now in any::<u64>(),
    ) {
        let wrong_dir = match op.direction() {
            Direction::Inbound => Direction::Outbound,
            Direction::Outbound => Direction::Inbound,
        };
        let policy = make_policy(class, all_ops(), relay_granted, None, None);
        prop_assert_eq!(
            decide(Some(&policy), op, wrong_dir, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );
        prop_assert_eq!(
            decide(None, op, wrong_dir, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );
    }

    /// Missing policy, `PeerClass::Unknown`, or `now` outside `[valid_from, expires_at)`
    /// always resolves to `Deny(UnknownPeer)` for any correctly directed operation.
    #[test]
    fn unknown_or_out_of_window_policy_is_always_denied(
        class in class_strategy(),
        op in operation_strategy(),
        gate in gate_strategy(),
        valid_from in 10u64..=5_000u64,
        span in 1u64..=1_000u64,
    ) {
        let dir = op.direction();
        let expires_at = valid_from.saturating_add(span);

        prop_assert_eq!(
            decide(None, op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        let unknown_pol = make_policy(PeerClass::Unknown, all_ops(), true, None, None);
        prop_assert_eq!(
            decide(Some(&unknown_pol), op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        let bounded = make_policy(class, all_ops(), true, Some(valid_from), Some(expires_at));
        prop_assert!(!bounded.in_force_at(valid_from.saturating_sub(1)));
        prop_assert!(!bounded.in_force_at(expires_at));
        prop_assert_eq!(
            decide(Some(&bounded), op, dir, &gate, valid_from.saturating_sub(1)),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&bounded), op, dir, &gate, expires_at),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    /// Inbound `AcceptData` never waives any `GateEvidence` flag — even for
    /// `FullyTrusted` — and `SendOnly` always refuses `AcceptData` with
    /// `ClassForbids`, while `AcceptSignedFrom` always refuses `SendData` with
    /// `ClassForbids`.
    #[test]
    fn inbound_gate_never_waived_and_class_asymmetry_holds(
        gate in gate_strategy(),
        now in any::<u64>(),
    ) {
        let full = make_policy(PeerClass::FullyTrusted, all_ops(), true, None, None);
        let expected_full_accept = if gate.passed() {
            Decision::Allow
        } else {
            Decision::Deny(DenyReason::GateNotPassed)
        };
        prop_assert_eq!(
            decide(Some(&full), Operation::AcceptData, Direction::Inbound, &gate, now),
            expected_full_accept
        );

        let accept_only = make_policy(PeerClass::AcceptSignedFrom, all_ops(), true, None, None);
        prop_assert_eq!(
            decide(Some(&accept_only), Operation::AcceptData, Direction::Inbound, &gate, now),
            expected_full_accept
        );
        prop_assert_eq!(
            decide(Some(&accept_only), Operation::SendData, Direction::Outbound, &gate, now),
            Decision::Deny(DenyReason::ClassForbids)
        );

        let send_only = make_policy(PeerClass::SendOnly, all_ops(), true, None, None);
        prop_assert_eq!(
            decide(Some(&send_only), Operation::AcceptData, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::ClassForbids)
        );
        prop_assert_eq!(
            decide(Some(&send_only), Operation::SendData, Direction::Outbound, &gate, now),
            Decision::Allow
        );
    }

    /// `CompletenessAuthority` and `CrossTenantAccess` are never granted by
    /// any non-unknown peer class. `QueryRelay` requires an outbound class
    /// and a separate explicit relay grant.
    #[test]
    fn privileged_operations_and_relay_grant_invariants(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        relay_granted in any::<bool>(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, all_ops(), relay_granted, None, None);
        let gate = GateEvidence::all_pass();

        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::CompletenessAuthority,
                Operation::CompletenessAuthority.direction(),
                &gate,
                now,
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::CrossTenantAccess,
                Operation::CrossTenantAccess.direction(),
                &gate,
                now,
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );

        let expected_relay = if class == PeerClass::AcceptSignedFrom {
                Decision::Deny(DenyReason::ClassForbids)
            } else if relay_granted {
            Decision::Allow
        } else {
            Decision::Deny(DenyReason::NotGrantedByClass)
        };
        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::QueryRelay,
                Operation::QueryRelay.direction(),
                &gate,
                now,
            ),
            expected_relay
        );
    }
}
