//! Property-based tests for `id_sync::relay_gate` (Crate Audit 1A, Run 0429).
//!
//! Covers `AllowlistFrontier` allow/revoke/prune invariants and `RelayGate::decide`
//! total-function enforcement: unauthorized origin refusal, authorized forward
//! with appended hop, duplicate suppression, hop-cap enforcement, and tampered
//! envelope rejection.

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn allowlist_frontier_allow_and_revoke_maintain_counts(
        group in "[a-z0-9_-]{1,16}",
        origins in proptest::collection::hash_set("[0-9a-f]{64}", 1..8),
    ) {
        let mut frontier = AllowlistFrontier::new();
        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);

        for origin in &origins {
            frontier.allow(&group, origin);
            prop_assert!(frontier.is_authorized(origin, &group));
        }
        prop_assert_eq!(frontier.group_count(), 1);
        prop_assert_eq!(frontier.member_count(&group), origins.len());
        prop_assert!(!frontier.is_empty());

        for origin in &origins {
            prop_assert!(frontier.revoke(&group, origin));
            prop_assert!(!frontier.is_authorized(origin, &group));
            prop_assert!(!frontier.revoke(&group, origin));
        }
        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);
        prop_assert_eq!(frontier.member_count(&group), 0);
    }

    #[test]
    fn relay_gate_enforces_auth_dedupe_and_tamper_rejection(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,16}",
        sequence in any::<u64>(),
        payload in proptest::collection::vec(any::<u8>(), 0..64),
        at in any::<u64>(),
        received_at in any::<u64>(),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);

        let envelope = ChainedEnvelope::signed(
            &origin_key,
            &group,
            sequence,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: payload },
            at,
        )
        .map_err(|err| TestCaseError::fail(err.to_string()))?;

        let origin_id = envelope.origin.clone();
        let relayed = RelayedMessage::new(envelope.clone());

        // 1. Unauthorized origin is refused before forwarding.
        let mut gate = RelayGate::new(&relay_key, AllowlistFrontier::new());
        let d_unauth = gate.decide(&relayed, received_at);
        prop_assert_eq!(
            d_unauth,
            GateDecision::Refuse(GateRefusal::NotAuthorized {
                origin: origin_id.clone(),
                group: group.clone(),
            })
        );
        prop_assert_eq!(gate.forwarded(), 0);

        // 2. After authorizing origin, first decision forwards and appends this relay's hop.
        gate.frontier_mut().allow(&group, &origin_id);
        let d_fwd = gate.decide(&relayed, received_at);
        match d_fwd {
            GateDecision::Forward(forwarded) => {
                prop_assert_eq!(forwarded.hops.len(), 1);
                prop_assert_eq!(&forwarded.hops[0].relay_id, &gate.relay_id());
                prop_assert!(forwarded.verify_envelope().is_ok());
                prop_assert!(forwarded.check_hops().is_ok());
            }
            GateDecision::Refuse(reason) => {
                return Err(TestCaseError::fail(format!(
                    "expected Forward, got Refuse({reason})"
                )));
            }
        }
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);

        // 3. Re-presenting the same message is refused as Duplicate.
        let d_dup = gate.decide(&relayed, received_at.saturating_add(1));
        prop_assert_eq!(d_dup, GateDecision::Refuse(GateRefusal::Duplicate));

        // 4. Tampered envelope is refused as InvalidEnvelope.
        let mut bad_env = envelope;
        bad_env.sequence = bad_env.sequence.saturating_add(1);
        let bad_relayed = RelayedMessage::new(bad_env);
        let d_bad = gate.decide(&bad_relayed, received_at.saturating_add(2));
        prop_assert!(matches!(
            d_bad,
            GateDecision::Refuse(GateRefusal::InvalidEnvelope(_))
        ));
    }

    #[test]
    fn relay_gate_zero_max_hops_refuses_with_cap_reached(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,16}",
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);

        let envelope = ChainedEnvelope::signed(
            &origin_key,
            &group,
            1,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: vec![1, 2, 3] },
            42,
        )
        .map_err(|err| TestCaseError::fail(err.to_string()))?;

        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &envelope.origin);
        let mut gate = RelayGate::with_max_hops(&relay_key, frontier, 0);
        let decision = gate.decide(&RelayedMessage::new(envelope), 43);
        prop_assert_eq!(decision, GateDecision::Refuse(GateRefusal::CapReached));
    }
}

#[test]
fn gate_refusal_codes_are_stable() {
    assert_eq!(GateRefusal::Duplicate.code(), "duplicate");
    assert_eq!(GateRefusal::AlreadyInChain.code(), "already_in_chain");
    assert_eq!(GateRefusal::CapReached.code(), "cap_reached");
}
