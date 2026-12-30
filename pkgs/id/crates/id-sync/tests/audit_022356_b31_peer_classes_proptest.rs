//! Property-based invariants for `federation::slices::b31_peer_classes`.
//!
//! Covers directional peer-class policy matrix decisions across `FullyTrusted`,
//! `SendOnly`, `AcceptSignedFrom`, and `Unknown`, universal gate non-bypass,
//! policy validity windows (`valid_from` / `expires_at`), separate relay grant
//! enforcement, never-granted operations (`CompletenessAuthority`,
//! `CrossTenantAccess`), direction validation, and `GateEvidence` helpers.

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

fn arb_direction() -> impl Strategy<Value = Direction> {
    prop_oneof![Just(Direction::Inbound), Just(Direction::Outbound)]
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

proptest! {
    #[test]
    fn peer_class_matrix_security_invariants(
        class in arb_class(),
        op in arb_operation(),
        dir in arb_direction(),
        gate in arb_gate(),
        allow_accept in any::<bool>(),
        allow_send in any::<bool>(),
        relay_granted in any::<bool>(),
        now in 100u64..10_000,
    ) {
        // GateEvidence invariants
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        prop_assert!(gate.failed_count() <= 4);

        let mut ops = BTreeSet::new();
        if allow_accept {
            ops.insert(Operation::AcceptData);
        }
        if allow_send {
            ops.insert(Operation::SendData);
        }
        let policy = PeerPolicy {
            peer_id: "peer-1".to_owned(),
            class,
            operations: ops,
            relay_granted,
            scope: "scope-main".to_owned(),
            policy_version: 1,
            valid_from: Some(50),
            expires_at: Some(20_000),
        };

        let verdict = decide(Some(&policy), op, dir, &gate, now);

        // Wrong direction is always rejected first.
        if dir != op.direction() {
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::WrongDirection));
            return Ok(());
        }

        // Unknown class always denies with UnknownPeer.
        if class == PeerClass::Unknown {
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::UnknownPeer));
            return Ok(());
        }

        // CompletenessAuthority and CrossTenantAccess are never granted by any class.
        if matches!(
            op,
            Operation::CompletenessAuthority | Operation::CrossTenantAccess
        ) {
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotGrantedByClass));
            return Ok(());
        }

        // Universal gate is never waived for AcceptData (even for FullyTrusted).
        if op == Operation::AcceptData && !gate.passed() {
            prop_assert!(!verdict.is_allowed());
            if matches!(class, PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom)
                && allow_accept
            {
                prop_assert_eq!(verdict, Decision::Deny(DenyReason::GateNotPassed));
            }
        }

        // SendOnly never accepts inbound data; AcceptSignedFrom never sends or relays.
        if class == PeerClass::SendOnly && op == Operation::AcceptData {
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::ClassForbids));
        }
        if class == PeerClass::AcceptSignedFrom
            && matches!(op, Operation::SendData | Operation::QueryRelay)
        {
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::ClassForbids));
        }

        // QueryRelay requires explicit relay_granted on outbound-capable classes.
        if op == Operation::QueryRelay
            && matches!(class, PeerClass::FullyTrusted | PeerClass::SendOnly)
        {
            if relay_granted {
                prop_assert_eq!(verdict, Decision::Allow);
            } else {
                prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotGrantedByClass));
            }
        }

        // Decision helper consistency.
        prop_assert_eq!(verdict.is_allowed(), verdict.deny_reason().is_none());
    }

    #[test]
    fn policy_validity_window_and_absent_policy_default_unknown(
        valid_from in 10u64..1_000,
        span in 1u64..1_000,
        op in arb_operation(),
    ) {
        let expires_at = valid_from.saturating_add(span);
        let mut ops = BTreeSet::new();
        ops.insert(Operation::AcceptData);
        ops.insert(Operation::SendData);

        let policy = PeerPolicy {
            peer_id: "peer-1".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: ops,
            relay_granted: true,
            scope: "scope-main".to_owned(),
            policy_version: 2,
            valid_from: Some(valid_from),
            expires_at: Some(expires_at),
        };
        let gate = GateEvidence::all_pass();
        let dir = op.direction();

        // Absent policy always denies with UnknownPeer.
        prop_assert_eq!(
            decide(None, op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Before valid_from and at/after expires_at deny with UnknownPeer.
        prop_assert!(!policy.in_force_at(valid_from.saturating_sub(1)));
        prop_assert!(policy.in_force_at(valid_from));
        prop_assert!(policy.in_force_at(expires_at.saturating_sub(1)));
        prop_assert!(!policy.in_force_at(expires_at));

        prop_assert_eq!(
            decide(Some(&policy), op, dir, &gate, valid_from.saturating_sub(1)),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&policy), op, dir, &gate, expires_at),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }
}

#[test]
fn peer_class_operation_and_deny_reason_labels() {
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

    assert!(GateEvidence::all_pass().passed());
    assert_eq!(GateEvidence::all_pass().failed_count(), 0);
    assert_eq!(GateEvidence::default().failed_count(), 4);
}
