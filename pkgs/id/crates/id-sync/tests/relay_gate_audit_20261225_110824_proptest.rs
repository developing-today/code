#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_sync::relay_gate`.
//!
//! Covers validate-before-forward invariants across `AllowlistFrontier` and
//! `RelayGate`: allow/revoke pruning, valid member forwarding with unchanged
//! envelope bytes and appended hop, forged envelope refusal, unauthorized origin
//! refusal without dedupe pollution, duplicate/loop/hop-cap refusals, and
//! bounded dedupe capacity eviction accounting.
//!
//! Refs #4406, #20785.

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn origin_id(key: &SigningKey) -> String {
    hex_encode(&key.verifying_key().to_bytes())
}

fn signed_msg(
    origin_key: &SigningKey,
    group: &str,
    sequence: u64,
    payload: Vec<u8>,
    created_at: u64,
) -> RelayedMessage {
    let env = ChainedEnvelope::signed(
        origin_key,
        group,
        sequence,
        Vec::new(),
        "durable",
        ChainedContent::Inline { bytes: payload },
        created_at,
    )
    .unwrap();
    RelayedMessage::new(env)
}

proptest! {
    #[test]
    fn prop_allowlist_frontier_allow_revoke_and_pruning(
        group in "[a-z0-9_-]{1,12}",
        origin_a in "[a-f0-9]{4,16}",
        origin_b in "[a-f0-9]{4,16}",
    ) {
        prop_assume!(origin_a != origin_b);

        let mut frontier = AllowlistFrontier::new();
        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);
        prop_assert!(!frontier.is_authorized(&origin_a, &group));
        prop_assert!(!frontier.revoke(&group, &origin_a));

        frontier.allow(&group, &origin_a);
        frontier.allow(&group, &origin_b);
        prop_assert!(!frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 1);
        prop_assert_eq!(frontier.member_count(&group), 2);
        prop_assert!(frontier.is_authorized(&origin_a, &group));
        prop_assert!(frontier.is_authorized(&origin_b, &group));

        prop_assert!(frontier.revoke(&group, &origin_a));
        prop_assert!(!frontier.revoke(&group, &origin_a));
        prop_assert_eq!(frontier.member_count(&group), 1);
        prop_assert!(!frontier.is_authorized(&origin_a, &group));
        prop_assert!(frontier.is_authorized(&origin_b, &group));

        prop_assert!(frontier.revoke(&group, &origin_b));
        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);
        prop_assert_eq!(frontier.member_count(&group), 0);
    }

    #[test]
    fn prop_valid_member_forwards_once_then_dedupes_and_detects_loop(
        relay_seed in any::<[u8; 32]>(),
        origin_seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,12}",
        sequence in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        received_at in any::<u64>(),
    ) {
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &origin_id(&origin_key));
        let mut gate = RelayGate::new(&relay_key, frontier);

        let inbound = signed_msg(&origin_key, &group, sequence, payload, 1_000);
        let expected_id = inbound.message_id().unwrap();

        let first = gate.decide(&inbound, received_at);
        prop_assert!(first.is_forward());
        prop_assert_eq!(first.refusal(), None);
        let GateDecision::Forward(forwarded) = first else {
            unreachable!();
        };
        prop_assert_eq!(forwarded.message_id().unwrap(), expected_id);
        prop_assert_eq!(&forwarded.envelope, &inbound.envelope);
        prop_assert_eq!(forwarded.hops.len(), 1);
        prop_assert_eq!(&forwarded.hops[0].relay, &gate.relay_id());
        prop_assert_eq!(&forwarded.hops[0].previous_hop, &None);
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);

        // Re-delivering the original inbound message is refused as Duplicate.
        let dup = gate.decide(&inbound, received_at);
        prop_assert!(!dup.is_forward());
        prop_assert_eq!(dup.refusal(), Some(&GateRefusal::Duplicate));
        prop_assert_eq!(GateRefusal::Duplicate.code(), "duplicate");

        // Echoing back the forwarded message carrying our own hop is AlreadyInChain.
        let echo = gate.decide(&forwarded, received_at);
        prop_assert_eq!(echo.refusal(), Some(&GateRefusal::AlreadyInChain));
        prop_assert_eq!(GateRefusal::AlreadyInChain.code(), "already_in_chain");
    }

    #[test]
    fn prop_forged_and_unauthorized_messages_never_occupy_dedupe(
        relay_seed in any::<[u8; 32]>(),
        origin_seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,12}",
        payload in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);

        // Unauthorized origin (empty frontier) is refused as NotAuthorized without dedupe mutation.
        let mut gate = RelayGate::new(&relay_key, AllowlistFrontier::new());
        let valid = signed_msg(&origin_key, &group, 0, payload, 1_000);
        let unauth = gate.decide(&valid, 2_000);
        prop_assert_eq!(
            unauth.refusal(),
            Some(&GateRefusal::NotAuthorized {
                origin: origin_id(&origin_key),
                group: group.clone(),
            })
        );
        prop_assert_eq!(gate.forwarded(), 0);

        // Authorizing later via frontier_mut allows the exact same message to forward.
        gate.frontier_mut().allow(&group, &origin_id(&origin_key));
        prop_assert!(gate.decide(&valid, 2_000).is_forward());
        prop_assert_eq!(gate.forwarded(), 1);

        // Tampered envelope content fails with InvalidEnvelope and does not increment dedupe.
        let mut forged = signed_msg(&origin_key, &group, 1, b"orig".to_vec(), 1_000);
        forged.envelope.content = ChainedContent::Inline {
            bytes: b"tampered".to_vec(),
        };
        let forged_dec = gate.decide(&forged, 2_000);
        prop_assert!(matches!(
            forged_dec,
            GateDecision::Refuse(GateRefusal::InvalidEnvelope(_))
        ));
        prop_assert_eq!(gate.forwarded(), 1);
    }

    #[test]
    fn prop_zero_hop_cap_and_bounded_dedupe_capacity_invariants(
        relay_seed in any::<[u8; 32]>(),
        origin_seed in any::<[u8; 32]>(),
        cap in 1usize..=6,
    ) {
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("g", &origin_id(&origin_key));

        // Zero max_hops refuses every authorized message with CapReached.
        let mut zero_cap_gate = RelayGate::with_max_hops(&relay_key, frontier.clone(), 0);
        prop_assert_eq!(zero_cap_gate.max_hops(), 0);
        let msg0 = signed_msg(&origin_key, "g", 0, b"a".to_vec(), 1_000);
        let zero_decision = zero_cap_gate.decide(&msg0, 2_000);
        prop_assert_eq!(
            zero_decision.refusal(),
            Some(&GateRefusal::CapReached)
        );
        prop_assert_eq!(zero_cap_gate.forwarded(), 0);

        // Bounded dedupe capacity caps retained entries and tracks evictions.
        let mut bounded = RelayGate::with_dedupe_capacity(&relay_key, frontier, cap);
        prop_assert_eq!(bounded.dedupe_capacity(), cap);
        prop_assert_eq!(bounded.dedupe_remaining_capacity(), cap);
        prop_assert_eq!(bounded.dedupe_remaining(), cap);

        for seq in 0..(cap + 2) {
            let m = signed_msg(&origin_key, "g", seq as u64, vec![seq as u8], 1_000);
            prop_assert!(bounded.decide(&m, 2_000).is_forward());
        }
        prop_assert!(bounded.is_dedupe_full());
        prop_assert_eq!(bounded.dedupe_len(), cap);
        prop_assert_eq!(bounded.dedupe_remaining_capacity(), 0);
        prop_assert_eq!(bounded.evicted_count(), 2);
    }
}
