//! Cross-module property-based tests for `b31_peer_classes` and `relay_gate`.
//!
//! Run `20261223-020459` (`b31_admission_relay_gate`, Rank 1).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
use proptest::prelude::*;

proptest! {
    #[test]
    fn b31_peer_class_matrix_never_bypasses_gate_or_grants_forbidden_ops(
        class_idx in 0u8..4,
        sig_ok in any::<bool>(),
        auth_ok in any::<bool>(),
        sem_ok in any::<bool>(),
        scope_ok in any::<bool>(),
        relay_granted in any::<bool>(),
        valid_from in 10u64..1_000,
        window in 10u64..1_000,
    ) {
        let class = match class_idx {
            0 => PeerClass::FullyTrusted,
            1 => PeerClass::SendOnly,
            2 => PeerClass::AcceptSignedFrom,
            _ => PeerClass::Unknown,
        };
        let mut ops = BTreeSet::new();
        ops.insert(Operation::AcceptData);
        ops.insert(Operation::SendData);
        ops.insert(Operation::QueryRelay);
        ops.insert(Operation::CompletenessAuthority);
        ops.insert(Operation::CrossTenantAccess);

        let expires_at = valid_from.saturating_add(window);
        let policy = PeerPolicy {
            peer_id: String::from("peer-a"),
            class,
            operations: ops,
            relay_granted,
            scope: String::from("world/default"),
            policy_version: 1,
            valid_from: Some(valid_from),
            expires_at: Some(expires_at),
        };
        let gate = GateEvidence {
            signature_valid: sig_ok,
            signer_authorized: auth_ok,
            semantically_valid: sem_ok,
            scope_authorized: scope_ok,
        };
        let now = valid_from;

        // No policy or outside validity window always fails closed as UnknownPeer.
        prop_assert_eq!(
            decide(None, Operation::AcceptData, Direction::Inbound, &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &GateEvidence::all_pass(), valid_from - 1),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &GateEvidence::all_pass(), expires_at + 1),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Wrong direction is always refused first.
        prop_assert_eq!(
            decide(Some(&policy), Operation::AcceptData, Direction::Outbound, &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::WrongDirection)
        );
        prop_assert_eq!(
            decide(Some(&policy), Operation::SendData, Direction::Inbound, &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::WrongDirection)
        );

        // CompletenessAuthority and CrossTenantAccess are never granted by any class.
        let comp = decide(Some(&policy), Operation::CompletenessAuthority, Direction::Inbound, &GateEvidence::all_pass(), now);
        let cross = decide(Some(&policy), Operation::CrossTenantAccess, Direction::Inbound, &GateEvidence::all_pass(), now);
        prop_assert_ne!(comp, Decision::Allow);
        prop_assert_ne!(cross, Decision::Allow);

        // Inbound AcceptData requires full gate evidence even for FullyTrusted.
        let accept = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
        match class {
            PeerClass::Unknown => prop_assert_eq!(accept, Decision::Deny(DenyReason::UnknownPeer)),
            PeerClass::SendOnly => prop_assert_eq!(accept, Decision::Deny(DenyReason::ClassForbids)),
            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                if gate.passed() {
                    prop_assert_eq!(accept, Decision::Allow);
                } else {
                    prop_assert_eq!(accept, Decision::Deny(DenyReason::GateNotPassed));
                }
            }
        }

        // Outbound SendData respects class boundaries.
        let send = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, now);
        match class {
            PeerClass::Unknown => prop_assert_eq!(send, Decision::Deny(DenyReason::UnknownPeer)),
            PeerClass::AcceptSignedFrom => prop_assert_eq!(send, Decision::Deny(DenyReason::ClassForbids)),
            PeerClass::FullyTrusted | PeerClass::SendOnly => prop_assert_eq!(send, Decision::Allow),
        }

        // QueryRelay requires an outbound-capable class and an explicit grant.
        let relay = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &GateEvidence::all_pass(), now);
        if class == PeerClass::Unknown {
            prop_assert_eq!(relay, Decision::Deny(DenyReason::UnknownPeer));
        } else if class == PeerClass::AcceptSignedFrom {
            prop_assert_eq!(relay, Decision::Deny(DenyReason::ClassForbids));
        } else if !relay_granted {
            prop_assert_eq!(relay, Decision::Deny(DenyReason::NotGrantedByClass));
        } else {
            prop_assert_eq!(relay, Decision::Allow);
        }
    }

    #[test]
    fn relay_gate_forwards_authorized_and_refuses_unauthorized_duplicates_and_loops(
        origin_key_bytes in any::<[u8; 32]>(),
        relay_key_bytes in any::<[u8; 32]>(),
        group in "[a-z][a-z0-9_-]{1,15}",
        seq in 1u64..10_000,
        payload in prop::collection::vec(any::<u8>(), 1..64),
        at in 1_000u64..100_000,
    ) {
        prop_assume!(origin_key_bytes != relay_key_bytes);

        let origin_key = SigningKey::from_bytes(&origin_key_bytes);
        let relay_key = SigningKey::from_bytes(&relay_key_bytes);

        let Ok(env) = ChainedEnvelope::signed(
            &origin_key,
            &group,
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: payload },
            at,
        ) else {
            return Err(TestCaseError::fail("ChainedEnvelope::signed failed"));
        };
        let Ok(orig_id) = env.message_id() else {
            return Err(TestCaseError::fail("message_id failed"));
        };
        let msg = RelayedMessage::new(env.clone());

        // Unauthorized origin is refused before forwarding.
        let mut closed_gate = RelayGate::new(&relay_key, AllowlistFrontier::new());
        prop_assert_eq!(
            closed_gate.decide(&msg, at + 1),
            GateDecision::Refuse(GateRefusal::NotAuthorized {
                origin: env.origin.clone(),
                group: group.clone(),
            })
        );
        prop_assert_eq!(closed_gate.forwarded(), 0);

        // Authorized origin is forwarded with hop appended and unchanged message ID.
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &env.origin);
        let mut gate = RelayGate::with_max_hops(&relay_key, frontier, 2);

        let forwarded = match gate.decide(&msg, at + 1) {
            GateDecision::Forward(m) => m,
            other => return Err(TestCaseError::fail(format!("expected Forward, got {other:?}"))),
        };
        prop_assert_eq!(forwarded.hops.len(), 1);
        let relay_id = gate.relay_id();
        prop_assert_eq!(forwarded.hops[0].relay.as_str(), relay_id.as_str());
        let Ok(fwd_id) = forwarded.envelope.message_id() else {
            return Err(TestCaseError::fail("forwarded message_id failed"));
        };
        prop_assert_eq!(fwd_id, orig_id);
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);

        // Re-submitting the same message triggers Duplicate refusal.
        prop_assert_eq!(
            gate.decide(&msg, at + 2),
            GateDecision::Refuse(GateRefusal::Duplicate)
        );

        // A fresh gate with the same relay key refuses a message that already carries its hop.
        let mut frontier2 = AllowlistFrontier::new();
        frontier2.allow(&group, &env.origin);
        let mut fresh_same_relay = RelayGate::with_max_hops(&relay_key, frontier2, 4);
        prop_assert_eq!(
            fresh_same_relay.decide(&forwarded, at + 3),
            GateDecision::Refuse(GateRefusal::AlreadyInChain)
        );
    }
}
