#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_sync::federation::slices::b31_peer_classes`
//! directional peer-class policy matrix, validity window bounds, and universal
//! gate enforcement (Refs #10186).

use std::collections::BTreeSet;

use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};

fn policy_for(
    class: PeerClass,
    ops: &[Operation],
    relay_granted: bool,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-alpha".to_owned(),
        class,
        operations: ops.iter().copied().collect::<BTreeSet<_>>(),
        relay_granted,
        scope: "scope/core".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

#[test]
fn wire_labels_directions_and_gate_evidence_counters_match_contract() {
    assert_eq!(PeerClass::FullyTrusted.as_str(), "fully_trusted");
    assert_eq!(PeerClass::SendOnly.as_str(), "send_only");
    assert_eq!(PeerClass::AcceptSignedFrom.as_str(), "accept_signed_from");
    assert_eq!(PeerClass::Unknown.as_str(), "unknown");

    assert_eq!(Operation::AcceptData.as_str(), "accept_data");
    assert_eq!(Operation::AcceptData.direction(), Direction::Inbound);
    assert_eq!(Operation::SendData.as_str(), "send_data");
    assert_eq!(Operation::SendData.direction(), Direction::Outbound);
    assert_eq!(Operation::QueryRelay.as_str(), "query_relay");
    assert_eq!(Operation::QueryRelay.direction(), Direction::Outbound);
    assert_eq!(
        Operation::CompletenessAuthority.as_str(),
        "completeness_authority"
    );
    assert_eq!(
        Operation::CompletenessAuthority.direction(),
        Direction::Inbound
    );
    assert_eq!(Operation::CrossTenantAccess.as_str(), "cross_tenant_access");
    assert_eq!(Operation::CrossTenantAccess.direction(), Direction::Inbound);

    assert_eq!(DenyReason::UnknownPeer.as_str(), "unknown_peer");
    assert_eq!(DenyReason::NotConfigured.as_str(), "not_configured");
    assert_eq!(DenyReason::ClassForbids.as_str(), "class_forbids");
    assert_eq!(DenyReason::GateNotPassed.as_str(), "gate_not_passed");
    assert_eq!(
        DenyReason::NotGrantedByClass.as_str(),
        "not_granted_by_class"
    );
    assert_eq!(DenyReason::WrongDirection.as_str(), "wrong_direction");

    let all = GateEvidence::all_pass();
    assert!(all.passed());
    assert_eq!(all.failed_count(), 0);

    let none = GateEvidence::default();
    assert!(!none.passed());
    assert_eq!(none.failed_count(), 4);

    let partial = GateEvidence {
        signature_valid: true,
        signer_authorized: false,
        semantically_valid: true,
        scope_authorized: false,
    };
    assert!(!partial.passed());
    assert_eq!(partial.failed_count(), 2);
}

#[test]
fn wrong_direction_and_unknown_or_expired_policies_fail_closed() {
    let pass = GateEvidence::all_pass();
    let policy = policy_for(
        PeerClass::FullyTrusted,
        &[Operation::AcceptData, Operation::SendData],
        true,
        Some(100),
        Some(200),
    );

    // WrongDirection precedes policy lookup, even when policy is None.
    let wrong_accept = decide(None, Operation::AcceptData, Direction::Outbound, &pass, 150);
    assert!(!wrong_accept.is_allowed());
    assert_eq!(wrong_accept.deny_reason(), Some(DenyReason::WrongDirection));

    let wrong_send = decide(
        Some(&policy),
        Operation::SendData,
        Direction::Inbound,
        &pass,
        150,
    );
    assert_eq!(wrong_send, Decision::Deny(DenyReason::WrongDirection));

    // Validity window: valid_from inclusive, expires_at exclusive.
    assert!(!policy.in_force_at(99));
    assert!(policy.in_force_at(100));
    assert!(policy.in_force_at(199));
    assert!(!policy.in_force_at(200));

    assert_eq!(
        decide(
            Some(&policy),
            Operation::SendData,
            Direction::Outbound,
            &pass,
            99
        ),
        Decision::Deny(DenyReason::UnknownPeer)
    );
    assert_eq!(
        decide(
            Some(&policy),
            Operation::SendData,
            Direction::Outbound,
            &pass,
            100
        ),
        Decision::Allow
    );
    assert_eq!(
        decide(
            Some(&policy),
            Operation::SendData,
            Direction::Outbound,
            &pass,
            200
        ),
        Decision::Deny(DenyReason::UnknownPeer)
    );

    // Explicit Unknown class or None policy defaults to UnknownPeer.
    let unknown_policy = policy_for(
        PeerClass::Unknown,
        &[Operation::AcceptData, Operation::SendData],
        true,
        None,
        None,
    );
    assert_eq!(
        decide(None, Operation::AcceptData, Direction::Inbound, &pass, 150),
        Decision::Deny(DenyReason::UnknownPeer)
    );
    assert_eq!(
        decide(
            Some(&unknown_policy),
            Operation::AcceptData,
            Direction::Inbound,
            &pass,
            150
        ),
        Decision::Deny(DenyReason::UnknownPeer)
    );
}

#[test]
fn fully_trusted_never_bypasses_gate_or_unconfigured_operations() {
    let pass = GateEvidence::all_pass();
    let configured = policy_for(
        PeerClass::FullyTrusted,
        &[Operation::AcceptData, Operation::SendData],
        false,
        None,
        None,
    );

    assert!(
        decide(
            Some(&configured),
            Operation::AcceptData,
            Direction::Inbound,
            &pass,
            500
        )
        .is_allowed()
    );
    assert_eq!(
        decide(
            Some(&configured),
            Operation::AcceptData,
            Direction::Inbound,
            &pass,
            500
        )
        .deny_reason(),
        None
    );

    // Failing any single gate check denies inbound acceptance even for FullyTrusted.
    for failing_gate in [
        GateEvidence {
            signature_valid: false,
            ..pass
        },
        GateEvidence {
            signer_authorized: false,
            ..pass
        },
        GateEvidence {
            semantically_valid: false,
            ..pass
        },
        GateEvidence {
            scope_authorized: false,
            ..pass
        },
    ] {
        assert_eq!(
            decide(
                Some(&configured),
                Operation::AcceptData,
                Direction::Inbound,
                &failing_gate,
                500
            ),
            Decision::Deny(DenyReason::GateNotPassed)
        );
    }

    // Unconfigured operation is denied even for FullyTrusted.
    let send_only_ops = policy_for(
        PeerClass::FullyTrusted,
        &[Operation::SendData],
        false,
        None,
        None,
    );
    assert_eq!(
        decide(
            Some(&send_only_ops),
            Operation::AcceptData,
            Direction::Inbound,
            &pass,
            500
        ),
        Decision::Deny(DenyReason::NotConfigured)
    );
}

#[test]
fn directional_classes_relay_grant_and_never_granted_operations() {
    let pass = GateEvidence::all_pass();
    let fail = GateEvidence::default();

    // SendOnly: outbound SendData allowed when configured (gate ignored), inbound forbidden.
    let send_only = policy_for(
        PeerClass::SendOnly,
        &[Operation::AcceptData, Operation::SendData],
        true,
        None,
        None,
    );
    assert_eq!(
        decide(
            Some(&send_only),
            Operation::SendData,
            Direction::Outbound,
            &fail,
            10
        ),
        Decision::Allow
    );
    assert_eq!(
        decide(
            Some(&send_only),
            Operation::AcceptData,
            Direction::Inbound,
            &pass,
            10
        ),
        Decision::Deny(DenyReason::ClassForbids)
    );
    assert_eq!(
        decide(
            Some(&send_only),
            Operation::QueryRelay,
            Direction::Outbound,
            &fail,
            10
        ),
        Decision::Allow
    );

    // AcceptSignedFrom: inbound allowed only with gate pass; outbound SendData and QueryRelay forbidden even if relay_granted=true.
    let accept_only = policy_for(
        PeerClass::AcceptSignedFrom,
        &[Operation::AcceptData, Operation::SendData],
        true,
        None,
        None,
    );
    assert_eq!(
        decide(
            Some(&accept_only),
            Operation::AcceptData,
            Direction::Inbound,
            &pass,
            10
        ),
        Decision::Allow
    );
    assert_eq!(
        decide(
            Some(&accept_only),
            Operation::AcceptData,
            Direction::Inbound,
            &fail,
            10
        ),
        Decision::Deny(DenyReason::GateNotPassed)
    );
    assert_eq!(
        decide(
            Some(&accept_only),
            Operation::SendData,
            Direction::Outbound,
            &pass,
            10
        ),
        Decision::Deny(DenyReason::ClassForbids)
    );
    assert_eq!(
        decide(
            Some(&accept_only),
            Operation::QueryRelay,
            Direction::Outbound,
            &pass,
            10
        ),
        Decision::Deny(DenyReason::ClassForbids)
    );

    // QueryRelay without explicit relay_granted is NotGrantedByClass even for FullyTrusted.
    let ft_no_relay = policy_for(
        PeerClass::FullyTrusted,
        &[
            Operation::AcceptData,
            Operation::SendData,
            Operation::QueryRelay,
        ],
        false,
        None,
        None,
    );
    assert_eq!(
        decide(
            Some(&ft_no_relay),
            Operation::QueryRelay,
            Direction::Outbound,
            &pass,
            10
        ),
        Decision::Deny(DenyReason::NotGrantedByClass)
    );

    // CompletenessAuthority and CrossTenantAccess are never granted by any class.
    let ft_all = policy_for(
        PeerClass::FullyTrusted,
        &[
            Operation::AcceptData,
            Operation::SendData,
            Operation::QueryRelay,
            Operation::CompletenessAuthority,
            Operation::CrossTenantAccess,
        ],
        true,
        None,
        None,
    );
    assert_eq!(
        decide(
            Some(&ft_all),
            Operation::CompletenessAuthority,
            Direction::Inbound,
            &pass,
            10
        ),
        Decision::Deny(DenyReason::NotGrantedByClass)
    );
    assert_eq!(
        decide(
            Some(&ft_all),
            Operation::CrossTenantAccess,
            Direction::Inbound,
            &pass,
            10
        ),
        Decision::Deny(DenyReason::NotGrantedByClass)
    );
}
