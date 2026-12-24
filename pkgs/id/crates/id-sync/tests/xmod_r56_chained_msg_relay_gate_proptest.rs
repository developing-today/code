#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based tests for `chained_message` and `relay_gate`
//! (Run 56, Refs #4406).

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DedupeSet, RelayedMessage, chain_contains_relay,
    relay_refusal,
};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_chained_message_sign_verify_hops_and_dedupe_invariants(
        origin_seed in 1u8..80,
        relay1_seed in 81u8..160,
        relay2_seed in 161u8..240,
        seq in 1u64..10_000,
        at in 1_000u64..100_000,
        body in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let origin_sk = SigningKey::from_bytes(&[origin_seed; 32]);
        let relay1_sk = SigningKey::from_bytes(&[relay1_seed; 32]);
        let relay2_sk = SigningKey::from_bytes(&[relay2_seed; 32]);

        let env = ChainedEnvelope::signed(
            &origin_sk,
            "group-alpha",
            seq,
            Vec::new(),
            "chat.post",
            ChainedContent::Inline { bytes: body },
            at,
        )
        .expect("envelope signs cleanly");

        prop_assert!(env.validate().is_ok());
        prop_assert!(env.verify().is_ok());

        let msg_id = env.message_id().expect("message_id succeeds");
        prop_assert_eq!(env.message_id().unwrap(), msg_id.clone());

        let mut relayed = RelayedMessage::new(env.clone());
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());

        let hop1 = relayed.append_hop(&relay1_sk, at + 1).expect("hop1 appends");
        prop_assert!(chain_contains_relay(&relayed.hops, &hop1.relay));
        prop_assert!(relay_refusal(&relayed.hops, &hop1.relay, 4).is_some());
        prop_assert!(relayed.check_hops().is_ok());

        let hop2 = relayed.append_hop(&relay2_sk, at + 2).expect("hop2 appends");
        prop_assert!(chain_contains_relay(&relayed.hops, &hop2.relay));
        prop_assert!(relayed.check_hops().is_ok());

        // DedupeSet observes once, then reports duplicate (false).
        let mut dedupe = DedupeSet::with_capacity(4);
        prop_assert!(dedupe.is_empty());
        prop_assert_eq!(dedupe.observe(&env).unwrap(), true);
        prop_assert_eq!(dedupe.observe(&env).unwrap(), false);
        prop_assert!(dedupe.contains(&msg_id));
        prop_assert_eq!(dedupe.len(), 1);
    }

    #[test]
    fn prop_relay_gate_allowlist_forward_dedupe_and_revoke_invariants(
        origin_seed in 1u8..100,
        relay_seed in 101u8..200,
        seq in 1u64..10_000,
        at in 1_000u64..100_000,
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let origin_sk = SigningKey::from_bytes(&[origin_seed; 32]);
        let relay_sk = SigningKey::from_bytes(&[relay_seed; 32]);

        let env = ChainedEnvelope::signed(
            &origin_sk,
            "group-beta",
            seq,
            Vec::new(),
            "chat.post",
            ChainedContent::Inline { bytes: payload.clone() },
            at,
        )
        .expect("envelope signs");

        let mut frontier = AllowlistFrontier::new();
        prop_assert!(frontier.is_empty());
        frontier.allow("group-beta", &env.origin);
        prop_assert_eq!(frontier.group_count(), 1);
        prop_assert_eq!(frontier.member_count("group-beta"), 1);

        let mut gate = RelayGate::with_max_hops(&relay_sk, frontier, 4).with_dedupe_limit(16);
        prop_assert_eq!(gate.max_hops(), 4);
        prop_assert_eq!(gate.dedupe_capacity(), 16);
        prop_assert_eq!(gate.dedupe_remaining_capacity(), 16);
        prop_assert_eq!(gate.forwarded(), 0);

        let msg = RelayedMessage::new(env.clone());
        let first = gate.decide(&msg, at + 1);
        prop_assert!(matches!(first, GateDecision::Forward(_)));
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);
        prop_assert_eq!(gate.dedupe_remaining_capacity(), 15);

        // Second identical delivery is refused as Duplicate.
        let dup = gate.decide(&msg, at + 2);
        prop_assert!(matches!(dup, GateDecision::Refuse(GateRefusal::Duplicate)));

        // Revoking origin from frontier refuses a fresh sequence from that origin.
        prop_assert!(gate.frontier_mut().revoke("group-beta", &env.origin));
        let env2 = ChainedEnvelope::signed(
            &origin_sk,
            "group-beta",
            seq + 1,
            Vec::new(),
            "chat.post",
            ChainedContent::Inline { bytes: payload },
            at + 3,
        )
        .expect("env2 signs");
        let msg2 = RelayedMessage::new(env2);
        let refused = gate.decide(&msg2, at + 4);
        let refused_is_notauth = matches!(refused, GateDecision::Refuse(GateRefusal::NotAuthorized { .. }));
        prop_assert!(refused_is_notauth);
    }
}
