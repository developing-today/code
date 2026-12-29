#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::missing_panics_doc,
    clippy::missing_errors_doc,
    missing_docs
)]

//! Property-based tests for `id_sync::relay_gate` (#3796, #2036).
//!
//! Covers `AllowlistFrontier` allow/revoke/prune invariants, `RelayGate::decide`
//! check ordering and refusal codes, hop appending, cap enforcement, and
//! bounded dedupe cache eviction invariants.

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn key_id(key: &SigningKey) -> String {
    hex_encode(&key.verifying_key().to_bytes())
}

fn make_envelope(origin: &SigningKey, group: &str, seq: u64) -> ChainedEnvelope {
    ChainedEnvelope::signed(
        origin,
        group,
        seq,
        Vec::new(),
        "msg",
        ChainedContent::Inline {
            bytes: seq.to_le_bytes().to_vec(),
        },
        1_000,
    )
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn allowlist_frontier_allow_revoke_and_pruning(
        group in "[a-z0-9_-]{1,12}",
        seeds in prop::collection::btree_set(1_u8..=200_u8, 1..=6),
    ) {
        let mut frontier = AllowlistFrontier::new();
        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);

        let ids: Vec<String> = seeds.iter().map(|&s| key_id(&signing_key(s))).collect();
        for id in &ids {
            frontier.allow(&group, id);
            prop_assert!(frontier.is_authorized(id, &group));
        }
        prop_assert!(!frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 1);
        prop_assert_eq!(frontier.member_count(&group), ids.len());

        for (idx, id) in ids.iter().enumerate() {
            prop_assert!(frontier.revoke(&group, id));
            prop_assert!(!frontier.revoke(&group, id));
            prop_assert!(!frontier.is_authorized(id, &group));
            prop_assert_eq!(frontier.member_count(&group), ids.len() - idx - 1);
        }
        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);
    }

    #[test]
    fn gate_decision_order_and_forward_invariants(
        origin_seed in 1_u8..=50_u8,
        relay_seed in 51_u8..=100_u8,
        group in "[a-z0-9_-]{1,12}",
        seq in any::<u64>(),
        received_at in 1_000_u64..=100_000_u64,
    ) {
        let origin = signing_key(origin_seed);
        let relay = signing_key(relay_seed);
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &key_id(&origin));

        let mut gate = RelayGate::new(&relay, frontier);
        prop_assert_eq!(gate.relay_id(), key_id(&relay));

        let env = make_envelope(&origin, &group, seq);
        let msg = RelayedMessage::new(env.clone());

        // 1. Valid authorized message forwards with relay hop appended.
        let decision = gate.decide(&msg, received_at);
        prop_assert!(decision.is_forward());
        prop_assert_eq!(decision.refusal(), None);
        let forwarded = match decision {
            GateDecision::Forward(out) => out,
            GateDecision::Refuse(reason) => {
                prop_assert!(false, "expected Forward, got Refuse({reason})");
                unreachable!();
            }
        };
        prop_assert_eq!(forwarded.hops.len(), 1);
        let relay_id = gate.relay_id();
        prop_assert_eq!(forwarded.hops[0].relay.as_str(), relay_id.as_str());
        prop_assert_eq!(forwarded.message_id().unwrap(), msg.message_id().unwrap());
        prop_assert!(forwarded.check_hops().is_ok());
        prop_assert_eq!(gate.forwarded(), 1);

        // 2. Redelivery without our hop returns Duplicate.
        let dup = gate.decide(&msg, received_at + 1);
        prop_assert_eq!(dup.refusal(), Some(&GateRefusal::Duplicate));
        prop_assert_eq!(GateRefusal::Duplicate.code(), "duplicate");

        // 3. Echo carrying our own hop returns AlreadyInChain (ahead of Duplicate).
        let echo = gate.decide(&forwarded, received_at + 2);
        prop_assert_eq!(echo.refusal(), Some(&GateRefusal::AlreadyInChain));
        prop_assert_eq!(GateRefusal::AlreadyInChain.code(), "already_in_chain");

        // 4. Unauthorized origin is refused without consuming dedupe state.
        let outsider = signing_key(origin_seed.wrapping_add(150));
        let unauth_msg = RelayedMessage::new(make_envelope(&outsider, &group, seq));
        let unauth_decision = gate.decide(&unauth_msg, received_at + 3);
        prop_assert!(matches!(
            unauth_decision.refusal(),
            Some(GateRefusal::NotAuthorized { .. })
        ), "expected NotAuthorized refusal");
        prop_assert_eq!(gate.forwarded(), 1);

        // 5. Tampered envelope is refused with InvalidEnvelope.
        let mut tampered_env = env;
        tampered_env.sequence = tampered_env.sequence.wrapping_add(1);
        let tampered_decision = gate.decide(&RelayedMessage::new(tampered_env), received_at + 4);
        prop_assert!(matches!(
            tampered_decision.refusal(),
            Some(GateRefusal::InvalidEnvelope(_))
        ));
        prop_assert_eq!(gate.forwarded(), 1);

        // 6. Corrupted hop signature is refused with InvalidChain.
        let mut bad_chain = forwarded;
        bad_chain.hops[0].signature = "00".repeat(64);
        let chain_decision = gate.decide(&bad_chain, received_at + 5);
        prop_assert!(matches!(
            chain_decision.refusal(),
            Some(GateRefusal::InvalidChain(_))
        ));
        prop_assert_eq!(gate.forwarded(), 1);
    }

    #[test]
    fn gate_cap_reached_and_dedupe_eviction_invariants(
        max_hops in 1_usize..=3_usize,
        cap in 1_usize..=6_usize,
        count in 1_usize..=12_usize,
    ) {
        let origin = signing_key(1);
        let relay = signing_key(2);
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("grp", &key_id(&origin));

        // Cap enforcement test.
        let mut cap_gate = RelayGate::with_max_hops(&relay, frontier.clone(), max_hops);
        prop_assert_eq!(cap_gate.max_hops(), max_hops);
        let mut full_msg = RelayedMessage::new(make_envelope(&origin, "grp", 0));
        for idx in 0..max_hops {
            let hop_key = signing_key(30 + u8::try_from(idx).unwrap());
            full_msg
                .append_hop(&hop_key, 2_000 + u64::try_from(idx).unwrap())
                .unwrap();
        }
        let cap_decision = cap_gate.decide(&full_msg, 3_000);
        prop_assert_eq!(cap_decision.refusal(), Some(&GateRefusal::CapReached));
        prop_assert_eq!(GateRefusal::CapReached.code(), "cap_reached");

        // Bounded dedupe eviction test.
        let mut dedupe_gate = RelayGate::with_dedupe_capacity(&relay, frontier, cap);
        prop_assert_eq!(dedupe_gate.dedupe_capacity(), cap);
        for seq in 0..count {
            let msg = RelayedMessage::new(make_envelope(&origin, "grp", u64::try_from(seq).unwrap()));
            let decision = dedupe_gate.decide(&msg, 4_000 + u64::try_from(seq).unwrap());
            prop_assert!(decision.is_forward());
            prop_assert!(dedupe_gate.dedupe_len() <= cap);
            prop_assert_eq!(
                dedupe_gate.dedupe_remaining(),
                cap.saturating_sub(dedupe_gate.dedupe_len())
            );
            prop_assert_eq!(
                dedupe_gate.is_dedupe_full(),
                dedupe_gate.dedupe_len() >= cap
            );
        }
        prop_assert_eq!(
            dedupe_gate.evicted_count(),
            u64::try_from(count.saturating_sub(cap)).unwrap()
        );
    }
}
