//! Property-based audit suite for `id_sync::federation::slices::b31_peer_classes`
//! (`Refs #4406`, `Refs #25105`).
//!
//! Covers directional peer-class policy matrix invariants: unknown-peer and
//! expired/not-yet-valid policy defaults, direction-mismatch precedence,
//! non-waivable universal gate enforcement (even for `FullyTrusted`),
//! `SendOnly` / `AcceptSignedFrom` directional prohibitions, `QueryRelay`
//! explicit-grant rules, and absolute denial of `CompletenessAuthority` and
//! `CrossTenantAccess`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use proptest::prelude::*;

fn arb_class() -> impl Strategy<Value = PeerClass> {
    prop::sample::select(vec![
        PeerClass::FullyTrusted,
        PeerClass::SendOnly,
        PeerClass::AcceptSignedFrom,
        PeerClass::Unknown,
    ])
}

fn arb_operation() -> impl Strategy<Value = Operation> {
    prop::sample::select(vec![
        Operation::AcceptData,
        Operation::SendData,
        Operation::QueryRelay,
        Operation::CompletenessAuthority,
        Operation::CrossTenantAccess,
    ])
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

fn opposite(dir: Direction) -> Direction {
    match dir {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

proptest! {
    #[test]
    fn wrong_direction_always_denies_before_policy_or_gate(
        class in arb_class(),
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        op in arb_operation(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-x".to_owned(),
            class,
            operations: ops,
            relay_granted,
            scope: "s1".to_owned(),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };
        let wrong = opposite(op.direction());
        prop_assert_eq!(
            decide(None, op, wrong, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );
        prop_assert_eq!(
            decide(Some(&policy), op, wrong, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );
    }

    #[test]
    fn unknown_and_out_of_window_policies_always_deny_unknown_peer(
        class in arb_class(),
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        op in arb_operation(),
        gate in arb_gate(),
        valid_from in 10u64..=10_000u64,
        span in 1u64..=5_000u64,
    ) {
        let expires_at = valid_from.saturating_add(span);
        let dir = op.direction();

        // No policy at all -> UnknownPeer.
        prop_assert_eq!(
            decide(None, op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Explicit Unknown class -> UnknownPeer even in window.
        let unknown_pol = PeerPolicy {
            peer_id: "p".to_owned(),
            class: PeerClass::Unknown,
            operations: ops.clone(),
            relay_granted,
            scope: "s".to_owned(),
            policy_version: 1,
            valid_from: Some(valid_from),
            expires_at: Some(expires_at),
        };
        prop_assert_eq!(
            decide(Some(&unknown_pol), op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Any class before valid_from or at/after expires_at -> UnknownPeer.
        let bounded = PeerPolicy {
            class,
            operations: ops,
            ..unknown_pol
        };
        prop_assert!(!bounded.in_force_at(valid_from - 1));
        prop_assert!(bounded.in_force_at(valid_from));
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

    #[test]
    fn full_policy_matrix_enforces_gate_class_and_no_privilege_escalation(
        class in arb_class(),
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        op in arb_operation(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-m".to_owned(),
            class,
            operations: ops.clone(),
            relay_granted,
            scope: "s".to_owned(),
            policy_version: 2,
            valid_from: None,
            expires_at: None,
        };
        let decision = decide(Some(&policy), op, op.direction(), &gate, now);

        // GateEvidence invariants.
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        prop_assert!(gate.failed_count() <= 4);

        // Decision helper consistency.
        prop_assert_eq!(decision.is_allowed(), decision.deny_reason().is_none());

        // CompletenessAuthority and CrossTenantAccess are NEVER granted by any class.
        if matches!(
            op,
            Operation::CompletenessAuthority | Operation::CrossTenantAccess
        ) && class != PeerClass::Unknown
        {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::NotGrantedByClass));
        }

        // Inbound AcceptData never bypasses a failed gate, even for FullyTrusted.
        if op == Operation::AcceptData
            && matches!(class, PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom)
            && ops.contains(&Operation::AcceptData)
        {
            if gate.passed() {
                prop_assert_eq!(decision, Decision::Allow);
            } else {
                prop_assert_eq!(decision, Decision::Deny(DenyReason::GateNotPassed));
            }
        }

        // SendOnly forbids AcceptData; AcceptSignedFrom forbids SendData and QueryRelay.
        if class == PeerClass::SendOnly && op == Operation::AcceptData {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::ClassForbids));
        }
        if class == PeerClass::AcceptSignedFrom
            && matches!(op, Operation::SendData | Operation::QueryRelay)
        {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::ClassForbids));
        }

        // QueryRelay requires explicit relay_granted on an outbound-capable class.
        if op == Operation::QueryRelay
            && matches!(class, PeerClass::FullyTrusted | PeerClass::SendOnly)
        {
            if relay_granted {
                prop_assert_eq!(decision, Decision::Allow);
            } else {
                prop_assert_eq!(decision, Decision::Deny(DenyReason::NotGrantedByClass));
            }
        }
    }
}

#[test]
fn stable_labels_and_all_pass_gate() {
    let all = GateEvidence::all_pass();
    assert!(all.passed());
    assert_eq!(all.failed_count(), 0);

    assert_eq!(PeerClass::FullyTrusted.as_str(), "fully_trusted");
    assert_eq!(PeerClass::SendOnly.as_str(), "send_only");
    assert_eq!(PeerClass::AcceptSignedFrom.as_str(), "accept_signed_from");
    assert_eq!(PeerClass::Unknown.as_str(), "unknown");

    assert_eq!(Operation::AcceptData.as_str(), "accept_data");
    assert_eq!(Operation::SendData.as_str(), "send_data");
    assert_eq!(Operation::QueryRelay.as_str(), "query_relay");
    assert_eq!(
        Operation::CompletenessAuthority.as_str(),
        "completeness_authority"
    );
    assert_eq!(Operation::CrossTenantAccess.as_str(), "cross_tenant_access");

    assert_eq!(DenyReason::UnknownPeer.as_str(), "unknown_peer");
    assert_eq!(DenyReason::NotConfigured.as_str(), "not_configured");
    assert_eq!(DenyReason::ClassForbids.as_str(), "class_forbids");
    assert_eq!(DenyReason::GateNotPassed.as_str(), "gate_not_passed");
    assert_eq!(
        DenyReason::NotGrantedByClass.as_str(),
        "not_granted_by_class"
    );
    assert_eq!(DenyReason::WrongDirection.as_str(), "wrong_direction");
}
