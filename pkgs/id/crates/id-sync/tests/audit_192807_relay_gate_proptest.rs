//! Property-based tests for `id_sync::relay_gate` (Run 159 audit).
//!
//! Covers `AllowlistFrontier` allow/revoke pruning invariants, valid-member
//! forwarding with identical origin envelope and message ID, duplicate
//! suppression, unauthorized and forged-envelope refusal without occupying
//! dedupe capacity, bounded dedupe eviction/remaining counters, and loop/cap
//! refusal precedence. Refs #2036, #3796.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{HashMap, HashSet};

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, HopRecord, RelayedMessage};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use proptest::prelude::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn key_id(seed: u8) -> String {
    hex_encode(&key(seed).verifying_key().to_bytes())
}

fn signed_envelope(
    origin_seed: u8,
    group: &str,
    sequence: u64,
    payload: Vec<u8>,
) -> ChainedEnvelope {
    ChainedEnvelope::signed(
        &key(origin_seed),
        group,
        sequence,
        Vec::new(),
        "durable",
        ChainedContent::Inline { bytes: payload },
        1_000,
    )
    .unwrap()
}

proptest! {
    #[test]
    fn allowlist_frontier_allow_revoke_pruning(
        pairs in prop::collection::vec(("[a-z]{2,6}", "[a-f0-9]{4,8}"), 1..=12),
    ) {
        let mut frontier = AllowlistFrontier::new();
        let mut model: HashMap<String, HashSet<String>> = HashMap::new();

        for (group, origin) in &pairs {
            frontier.allow(group, origin);
            model.entry(group.clone()).or_default().insert(origin.clone());
            prop_assert!(frontier.is_authorized(origin, group));
            prop_assert_eq!(frontier.group_count(), model.len());
            prop_assert_eq!(frontier.member_count(group), model[group].len());
            prop_assert_eq!(frontier.is_empty(), model.is_empty());
        }

        for (group, origin) in &pairs {
            let expected_removed = model
                .get_mut(group)
                .is_some_and(|set| set.remove(origin));
            if model.get(group).is_some_and(HashSet::is_empty) {
                model.remove(group);
            }
            prop_assert_eq!(frontier.revoke(group, origin), expected_removed);
            prop_assert!(!frontier.is_authorized(origin, group));
            prop_assert_eq!(frontier.group_count(), model.len());
            prop_assert_eq!(frontier.member_count(group), model.get(group).map_or(0, HashSet::len));
        }

        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);
    }

    #[test]
    fn valid_member_forwards_and_redelivery_dedupes(
        origin_seed in 1u8..=50,
        relay_seed in 51u8..=100,
        sequence in 0u64..=10_000,
        payload in prop::collection::vec(any::<u8>(), 0..=64),
        received_at in 1_000u64..=100_000,
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-a", &key_id(origin_seed));
        let mut gate = RelayGate::new(&key(relay_seed), frontier);

        let inbound = RelayedMessage::new(signed_envelope(origin_seed, "group-a", sequence, payload));
        let msg_id = inbound.message_id().unwrap();

        let first = gate.decide(&inbound, received_at);
        prop_assert!(first.is_forward());
        prop_assert_eq!(first.refusal(), None);
        let GateDecision::Forward(forwarded) = first else {
            prop_assert!(false, "expected Forward");
            unreachable!();
        };
        prop_assert_eq!(&forwarded.envelope, &inbound.envelope);
        prop_assert_eq!(forwarded.message_id().unwrap(), msg_id);
        prop_assert_eq!(forwarded.hops.len(), 1);
        let relay_id = gate.relay_id();
        prop_assert_eq!(forwarded.hops[0].relay.as_str(), relay_id.as_str());
        prop_assert!(forwarded.hops[0].previous_hop.is_none());
        prop_assert_eq!(gate.forwarded(), 1);

        let dup = gate.decide(&inbound, received_at.saturating_add(1));
        prop_assert!(!dup.is_forward());
        prop_assert_eq!(dup.refusal(), Some(&GateRefusal::Duplicate));
        prop_assert_eq!(GateRefusal::Duplicate.code(), "duplicate");
        prop_assert_eq!(gate.forwarded(), 1);
    }

    #[test]
    fn unauthorized_and_forged_never_forward_or_occupy_dedupe(
        origin_seed in 1u8..=50,
        relay_seed in 51u8..=100,
        sequence in 0u64..=1_000,
    ) {
        // Empty frontier refuses as NotAuthorized without consuming dedupe.
        let mut unauth_gate = RelayGate::new(&key(relay_seed), AllowlistFrontier::new());
        let valid = RelayedMessage::new(signed_envelope(origin_seed, "group-a", sequence, b"ok".to_vec()));
        let d_unauth = unauth_gate.decide(&valid, 2_000);
        prop_assert!(!d_unauth.is_forward());
        prop_assert_eq!(
            d_unauth.refusal().map(GateRefusal::code),
            Some("not_authorized")
        );
        prop_assert_eq!(unauth_gate.forwarded(), 0);
        prop_assert_eq!(unauth_gate.dedupe_len(), 0);

        // Authorized frontier still refuses forged envelope before dedupe.
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-a", &key_id(origin_seed));
        let mut auth_gate = RelayGate::new(&key(relay_seed), frontier);
        let mut forged = signed_envelope(origin_seed, "group-a", sequence, b"orig".to_vec());
        forged.content = ChainedContent::Inline {
            bytes: b"tampered".to_vec(),
        };
        let d_forged = auth_gate.decide(&RelayedMessage::new(forged), 2_000);
        prop_assert!(!d_forged.is_forward());
        prop_assert_eq!(
            d_forged.refusal().map(GateRefusal::code),
            Some("invalid_envelope")
        );
        prop_assert_eq!(auth_gate.forwarded(), 0);
    }

    #[test]
    fn dedupe_capacity_eviction_and_remaining_slots(
        capacity in 1usize..=6,
        count in 1usize..=10,
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-a", &key_id(1));
        let mut gate = RelayGate::with_dedupe_capacity(&key(70), frontier, capacity);
        prop_assert_eq!(gate.dedupe_capacity(), capacity);

        for seq in 0..count {
            let msg = RelayedMessage::new(signed_envelope(1, "group-a", u64::try_from(seq).unwrap(), b"p".to_vec()));
            let d = gate.decide(&msg, 2_000 + u64::try_from(seq).unwrap());
            prop_assert!(d.is_forward());
        }

        let expected_len = count.min(capacity);
        let expected_evicted = u64::try_from(count.saturating_sub(capacity)).unwrap();
        prop_assert_eq!(gate.dedupe_len(), expected_len);
        prop_assert_eq!(gate.dedupe_remaining(), capacity - expected_len);
        prop_assert_eq!(gate.dedupe_remaining_capacity(), capacity - expected_len);
        prop_assert_eq!(gate.is_dedupe_full(), expected_len >= capacity);
        prop_assert_eq!(gate.evicted_count(), expected_evicted);
    }

    #[test]
    fn loop_and_cap_refusals_do_not_forward(
        origin_seed in 1u8..=40,
        relay_seed in 41u8..=80,
        other_seed in 81u8..=120,
        sequence in 0u64..=1_000,
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-a", &key_id(origin_seed));
        let mut gate = RelayGate::with_max_hops(&key(relay_seed), frontier, 1);
        prop_assert_eq!(gate.max_hops(), 1);

        // 1-hop chain from another relay hits max_hops = 1 -> CapReached.
        let cap_env = signed_envelope(origin_seed, "group-a", sequence, b"cap".to_vec());
        let cap_id = RelayedMessage::new(cap_env.clone()).message_id().unwrap();
        let cap_msg = RelayedMessage {
            envelope: cap_env,
            hops: vec![HopRecord::signed(&key(other_seed), &cap_id, None, 2_000).unwrap()],
        };
        let d_cap = gate.decide(&cap_msg, 2_001);
        prop_assert_eq!(d_cap.refusal(), Some(&GateRefusal::CapReached));
        prop_assert_eq!(GateRefusal::CapReached.code(), "cap_reached");
        prop_assert_eq!(gate.forwarded(), 0);

        // 1-hop chain containing this relay itself -> AlreadyInChain.
        let loop_env = signed_envelope(origin_seed, "group-a", sequence + 1, b"loop".to_vec());
        let loop_id = RelayedMessage::new(loop_env.clone()).message_id().unwrap();
        let loop_msg = RelayedMessage {
            envelope: loop_env,
            hops: vec![HopRecord::signed(&key(relay_seed), &loop_id, None, 2_000).unwrap()],
        };
        let d_loop = gate.decide(&loop_msg, 2_002);
        prop_assert_eq!(d_loop.refusal(), Some(&GateRefusal::AlreadyInChain));
        prop_assert_eq!(GateRefusal::AlreadyInChain.code(), "already_in_chain");
        prop_assert_eq!(gate.forwarded(), 0);
    }
}
