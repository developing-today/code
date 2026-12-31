//! Property-based tests for `id_sync::federation::slices::b31_peer_classes`:
//! direction checking, policy validity windows, non-waivable inbound `GateEvidence`,
//! class prohibitions (`FullyTrusted`, `SendOnly`, `AcceptSignedFrom`, `Unknown`),
//! and separate `relay_granted` / non-class-granted operations.

use std::collections::BTreeSet;

use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use proptest::prelude::*;

fn policy_with(
    class: PeerClass,
    ops: &[Operation],
    relay_granted: bool,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    let operations: BTreeSet<Operation> = ops.iter().copied().collect();
    PeerPolicy {
        peer_id: "peer-x".to_owned(),
        class,
        operations,
        relay_granted,
        scope: "notes".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #[test]
    fn wrong_direction_always_denies_with_wrong_direction(
        now in 0u64..100_000u64,
        relay_granted in any::<bool>(),
    ) {
        let p = policy_with(
            PeerClass::FullyTrusted,
            &[Operation::AcceptData, Operation::SendData],
            relay_granted,
            None,
            None,
        );
        let gate = GateEvidence::all_pass();

        prop_assert_eq!(
            decide(Some(&p), Operation::AcceptData, Direction::Outbound, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );
        prop_assert_eq!(
            decide(Some(&p), Operation::SendData, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );
        prop_assert_eq!(
            decide(None, Operation::SendData, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );
    }

    #[test]
    fn policy_validity_window_and_unknown_class_fail_closed(
        valid_from in 100u64..10_000u64,
        span in 1u64..10_000u64,
    ) {
        let expires_at = valid_from + span;
        let p = policy_with(
            PeerClass::FullyTrusted,
            &[Operation::SendData, Operation::AcceptData],
            true,
            Some(valid_from),
            Some(expires_at),
        );
        let gate = GateEvidence::all_pass();

        // Before valid_from -> UnknownPeer.
        prop_assert_eq!(
            decide(Some(&p), Operation::SendData, Direction::Outbound, &gate, valid_from - 1),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        // Inside [valid_from, expires_at) -> Allow.
        prop_assert_eq!(
            decide(Some(&p), Operation::SendData, Direction::Outbound, &gate, valid_from),
            Decision::Allow
        );
        prop_assert_eq!(
            decide(Some(&p), Operation::SendData, Direction::Outbound, &gate, expires_at - 1),
            Decision::Allow
        );
        // At or after expires_at -> UnknownPeer.
        prop_assert_eq!(
            decide(Some(&p), Operation::SendData, Direction::Outbound, &gate, expires_at),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Explicit PeerClass::Unknown and None policy always deny as UnknownPeer.
        let unk = policy_with(PeerClass::Unknown, &[Operation::SendData], true, None, None);
        prop_assert_eq!(
            decide(Some(&unk), Operation::SendData, Direction::Outbound, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(None, Operation::SendData, Direction::Outbound, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn inbound_accept_never_waives_gate_evidence_even_for_fully_trusted(
        sig in any::<bool>(),
        signer in any::<bool>(),
        sem in any::<bool>(),
        scope in any::<bool>(),
        now in 0u64..100_000u64,
    ) {
        let gate = GateEvidence {
            signature_valid: sig,
            signer_authorized: signer,
            semantically_valid: sem,
            scope_authorized: scope,
        };
        let expected = if sig && signer && sem && scope {
            Decision::Allow
        } else {
            Decision::Deny(DenyReason::GateNotPassed)
        };

        for class in [PeerClass::FullyTrusted, PeerClass::AcceptSignedFrom] {
            let p = policy_with(class, &[Operation::AcceptData], false, None, None);
            prop_assert_eq!(
                decide(Some(&p), Operation::AcceptData, Direction::Inbound, &gate, now),
                expected
            );
        }
    }

    #[test]
    fn class_prohibitions_relay_grants_and_never_granted_operations(
        relay_granted in any::<bool>(),
        now in 0u64..100_000u64,
    ) {
        let gate = GateEvidence::all_pass();

        // SendOnly forbids AcceptData, allows SendData when configured.
        let send_only = policy_with(
            PeerClass::SendOnly,
            &[Operation::SendData, Operation::AcceptData],
            relay_granted,
            None,
            None,
        );
        prop_assert_eq!(
            decide(Some(&send_only), Operation::AcceptData, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::ClassForbids)
        );
        prop_assert_eq!(
            decide(Some(&send_only), Operation::SendData, Direction::Outbound, &gate, now),
            Decision::Allow
        );

        // AcceptSignedFrom forbids SendData and forbids QueryRelay even if relay_granted is true.
        let accept_only = policy_with(
            PeerClass::AcceptSignedFrom,
            &[Operation::SendData, Operation::AcceptData],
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

        // FullyTrusted QueryRelay depends strictly on relay_granted.
        let trusted = policy_with(
            PeerClass::FullyTrusted,
            &[Operation::SendData, Operation::AcceptData],
            relay_granted,
            None,
            None,
        );
        let expected_relay = if relay_granted {
            Decision::Allow
        } else {
            Decision::Deny(DenyReason::NotGrantedByClass)
        };
        prop_assert_eq!(
            decide(Some(&trusted), Operation::QueryRelay, Direction::Outbound, &gate, now),
            expected_relay
        );

        // CompletenessAuthority and CrossTenantAccess are never granted by class.
        prop_assert_eq!(
            decide(
                Some(&trusted),
                Operation::CompletenessAuthority,
                Operation::CompletenessAuthority.direction(),
                &gate,
                now
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
        prop_assert_eq!(
            decide(
                Some(&trusted),
                Operation::CrossTenantAccess,
                Operation::CrossTenantAccess.direction(),
                &gate,
                now
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
    }
}
