#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Offline-replay adversarial tests for `id_sync::federation::slices::b31_peer_classes`.
//!
//! Covers universal gate enforcement for `fully_trusted`, directional class prohibitions,
//! wrong-direction precedence, half-open policy validity windows, unknown-peer fail-closed
//! defaults, never-granted authority classes, and explicit relay-grant + demotion behavior.
//!
//! ABI.md Boundary Note (2026-12-31, Run 218):
//! - Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//!   `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//!   and `pkgs/id/examples/roc-stdio/platform.roc`.
//! - Pure Rust `id-sync` adversarial test suite; declares no FFI exports,
//!   host shims, or Roc platform bindings (zero ABI drift).
//! - Refs #20792, Refs #20785.

use std::collections::BTreeSet;

use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};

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

fn make_policy(class: PeerClass, ops: BTreeSet<Operation>, relay_granted: bool) -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-alpha".to_owned(),
        class,
        operations: ops,
        relay_granted,
        scope: "scope:federation/default".to_owned(),
        policy_version: 1,
        valid_from: Some(100),
        expires_at: Some(200),
    }
}

#[test]
fn offline_replay_fully_trusted_never_waives_any_single_gate_failure() {
    let policy = make_policy(PeerClass::FullyTrusted, all_ops(), true);
    assert_eq!(
        decide(
            Some(&policy),
            Operation::AcceptData,
            Direction::Inbound,
            &GateEvidence::all_pass(),
            150,
        ),
        Decision::Allow
    );

    let single_failures = [
        GateEvidence {
            signature_valid: false,
            ..GateEvidence::all_pass()
        },
        GateEvidence {
            signer_authorized: false,
            ..GateEvidence::all_pass()
        },
        GateEvidence {
            semantically_valid: false,
            ..GateEvidence::all_pass()
        },
        GateEvidence {
            scope_authorized: false,
            ..GateEvidence::all_pass()
        },
    ];
    for evidence in single_failures {
        assert!(!evidence.passed());
        assert_eq!(evidence.failed_count(), 1);
        assert_eq!(
            decide(
                Some(&policy),
                Operation::AcceptData,
                Direction::Inbound,
                &evidence,
                150,
            ),
            Decision::Deny(DenyReason::GateNotPassed)
        );
    }

    // Even fully_trusted denies AcceptData when it is absent from configured operations.
    let mut ops_without_accept = all_ops();
    ops_without_accept.remove(&Operation::AcceptData);
    let unconfigured = make_policy(PeerClass::FullyTrusted, ops_without_accept, true);
    assert_eq!(
        decide(
            Some(&unconfigured),
            Operation::AcceptData,
            Direction::Inbound,
            &GateEvidence::all_pass(),
            150,
        ),
        Decision::Deny(DenyReason::NotConfigured)
    );
}

#[test]
fn offline_replay_directional_matrix_forbids_send_only_inbound_and_accept_signed_from_outbound() {
    let send_only = make_policy(PeerClass::SendOnly, all_ops(), true);
    assert_eq!(
        decide(
            Some(&send_only),
            Operation::AcceptData,
            Direction::Inbound,
            &GateEvidence::all_pass(),
            150,
        ),
        Decision::Deny(DenyReason::ClassForbids)
    );
    assert_eq!(
        decide(
            Some(&send_only),
            Operation::SendData,
            Direction::Outbound,
            &GateEvidence::default(),
            150,
        ),
        Decision::Allow
    );

    let accept_only = make_policy(PeerClass::AcceptSignedFrom, all_ops(), true);
    assert_eq!(
        decide(
            Some(&accept_only),
            Operation::AcceptData,
            Direction::Inbound,
            &GateEvidence::all_pass(),
            150,
        ),
        Decision::Allow
    );
    assert_eq!(
        decide(
            Some(&accept_only),
            Operation::SendData,
            Direction::Outbound,
            &GateEvidence::all_pass(),
            150,
        ),
        Decision::Deny(DenyReason::ClassForbids)
    );
    // Class prohibition precedes explicit relay_granted flag.
    assert_eq!(
        decide(
            Some(&accept_only),
            Operation::QueryRelay,
            Direction::Outbound,
            &GateEvidence::all_pass(),
            150,
        ),
        Decision::Deny(DenyReason::ClassForbids)
    );
}

#[test]
fn offline_replay_wrong_direction_precedes_unknown_peer_and_policy_window() {
    let cases = [
        (Operation::AcceptData, Direction::Outbound),
        (Operation::SendData, Direction::Inbound),
        (Operation::QueryRelay, Direction::Inbound),
        (Operation::CompletenessAuthority, Direction::Outbound),
        (Operation::CrossTenantAccess, Direction::Outbound),
    ];
    let expired = make_policy(PeerClass::FullyTrusted, all_ops(), true);
    for (op, wrong_dir) in cases {
        assert_eq!(
            decide(None, op, wrong_dir, &GateEvidence::all_pass(), 150),
            Decision::Deny(DenyReason::WrongDirection)
        );
        assert_eq!(
            decide(
                Some(&expired),
                op,
                wrong_dir,
                &GateEvidence::all_pass(),
                999
            ),
            Decision::Deny(DenyReason::WrongDirection)
        );
    }
}

#[test]
fn offline_replay_policy_validity_window_boundaries_and_unknown_default() {
    let policy = make_policy(PeerClass::FullyTrusted, all_ops(), true);
    assert!(!policy.in_force_at(99));
    assert!(policy.in_force_at(100));
    assert!(policy.in_force_at(199));
    assert!(!policy.in_force_at(200));

    assert_eq!(
        decide(
            Some(&policy),
            Operation::AcceptData,
            Direction::Inbound,
            &GateEvidence::all_pass(),
            99,
        ),
        Decision::Deny(DenyReason::UnknownPeer)
    );
    assert_eq!(
        decide(
            Some(&policy),
            Operation::AcceptData,
            Direction::Inbound,
            &GateEvidence::all_pass(),
            100,
        ),
        Decision::Allow
    );
    assert_eq!(
        decide(
            Some(&policy),
            Operation::AcceptData,
            Direction::Inbound,
            &GateEvidence::all_pass(),
            200,
        ),
        Decision::Deny(DenyReason::UnknownPeer)
    );

    // Inverted validity window is never in force.
    let mut inverted = policy.clone();
    inverted.valid_from = Some(200);
    inverted.expires_at = Some(100);
    assert!(!inverted.in_force_at(150));
    assert_eq!(
        decide(
            Some(&inverted),
            Operation::SendData,
            Direction::Outbound,
            &GateEvidence::all_pass(),
            150,
        ),
        Decision::Deny(DenyReason::UnknownPeer)
    );

    // Explicit PeerClass::Unknown denies all operations even inside a valid window.
    let explicit_unknown = make_policy(PeerClass::Unknown, all_ops(), true);
    assert_eq!(
        decide(
            Some(&explicit_unknown),
            Operation::SendData,
            Direction::Outbound,
            &GateEvidence::all_pass(),
            150,
        ),
        Decision::Deny(DenyReason::UnknownPeer)
    );
}

#[test]
fn offline_replay_completeness_and_cross_tenant_are_never_granted_by_any_class() {
    for class in [
        PeerClass::FullyTrusted,
        PeerClass::SendOnly,
        PeerClass::AcceptSignedFrom,
        PeerClass::Unknown,
    ] {
        let policy = make_policy(class, all_ops(), true);
        let expected = if class == PeerClass::Unknown {
            DenyReason::UnknownPeer
        } else {
            DenyReason::NotGrantedByClass
        };
        for op in [
            Operation::CompletenessAuthority,
            Operation::CrossTenantAccess,
        ] {
            assert_eq!(
                decide(
                    Some(&policy),
                    op,
                    Direction::Inbound,
                    &GateEvidence::all_pass(),
                    150,
                ),
                Decision::Deny(expected)
            );
        }
    }
}

#[test]
fn offline_replay_query_relay_requires_explicit_grant_and_respects_demotion_snapshot() {
    for class in [PeerClass::FullyTrusted, PeerClass::SendOnly] {
        let no_relay = make_policy(class, all_ops(), false);
        assert_eq!(
            decide(
                Some(&no_relay),
                Operation::QueryRelay,
                Direction::Outbound,
                &GateEvidence::all_pass(),
                150,
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );

        let with_relay = make_policy(class, all_ops(), true);
        assert_eq!(
            decide(
                Some(&with_relay),
                Operation::QueryRelay,
                Direction::Outbound,
                &GateEvidence::all_pass(),
                150,
            ),
            Decision::Allow
        );

        // Policy demotion to version 2 immediately revokes relay authority.
        let mut demoted = with_relay.clone();
        demoted.policy_version = 2;
        demoted.relay_granted = false;
        assert_eq!(
            decide(
                Some(&demoted),
                Operation::QueryRelay,
                Direction::Outbound,
                &GateEvidence::all_pass(),
                150,
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
    }
}
