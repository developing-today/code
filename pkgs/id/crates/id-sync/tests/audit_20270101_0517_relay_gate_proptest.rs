#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

//! Property-based tests for [`id_sync::relay_gate`].

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, HopRecord, RelayedMessage};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use proptest::prelude::*;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn key_id(seed: u8) -> String {
    to_hex(&key(seed).verifying_key().to_bytes())
}

fn signed_envelope(origin_seed: u8, sequence: u64, payload: Vec<u8>) -> ChainedEnvelope {
    ChainedEnvelope::signed(
        &key(origin_seed),
        "group-1",
        sequence,
        Vec::new(),
        "durable",
        ChainedContent::Inline { bytes: payload },
        1_000,
    )
    .expect("signing envelope succeeds")
}

#[derive(Debug, Clone)]
enum FrontierOp {
    Allow(u8, u8),
    Revoke(u8, u8),
    Check(u8, u8),
}

fn frontier_op_strategy() -> impl Strategy<Value = FrontierOp> {
    prop_oneof![
        (0u8..4, 0u8..6).prop_map(|(g, o)| FrontierOp::Allow(g, o)),
        (0u8..4, 0u8..6).prop_map(|(g, o)| FrontierOp::Revoke(g, o)),
        (0u8..4, 0u8..6).prop_map(|(g, o)| FrontierOp::Check(g, o)),
    ]
}

proptest! {
    #[test]
    fn allowlist_frontier_matches_reference_set_model(
        ops in prop::collection::vec(frontier_op_strategy(), 1..=64),
    ) {
        let mut frontier = AllowlistFrontier::new();
        let mut model: HashMap<String, HashSet<String>> = HashMap::new();

        for op in ops {
            match op {
                FrontierOp::Allow(g, o) => {
                    let group = format!("g-{g}");
                    let origin = format!("o-{o}");
                    frontier.allow(&group, &origin);
                    model.entry(group).or_default().insert(origin);
                }
                FrontierOp::Revoke(g, o) => {
                    let group = format!("g-{g}");
                    let origin = format!("o-{o}");
                    let got = frontier.revoke(&group, &origin);
                    let expected = if let Some(set) = model.get_mut(&group) {
                        let removed = set.remove(&origin);
                        if set.is_empty() {
                            model.remove(&group);
                        }
                        removed
                    } else {
                        false
                    };
                    prop_assert_eq!(got, expected);
                }
                FrontierOp::Check(g, o) => {
                    let group = format!("g-{g}");
                    let origin = format!("o-{o}");
                    let expected = model.get(&group).is_some_and(|s| s.contains(&origin));
                    prop_assert_eq!(frontier.is_authorized(&origin, &group), expected);
                }
            }
            prop_assert_eq!(frontier.group_count(), model.len());
            prop_assert_eq!(frontier.is_empty(), model.is_empty());
            for g in 0u8..4 {
                let group = format!("g-{g}");
                let expected_count = model.get(&group).map_or(0, HashSet::len);
                prop_assert_eq!(frontier.member_count(&group), expected_count);
            }
        }
    }

    #[test]
    fn authorized_message_forwards_preserving_envelope_and_dedupes_replay(
        relay_seed in 1u8..=100,
        origin_seed in 101u8..=200,
        sequence in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..=64),
        received_at in any::<u64>(),
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-1", &key_id(origin_seed));
        let mut gate = RelayGate::new(&key(relay_seed), frontier);

        let inbound = RelayedMessage::new(signed_envelope(origin_seed, sequence, payload));
        let expected_id = inbound.message_id().expect("message id");
        let decision = gate.decide(&inbound, received_at);
        prop_assert!(decision.is_forward());
        prop_assert_eq!(decision.refusal(), None);

        let GateDecision::Forward(out) = decision else {
            return Err(TestCaseError::fail("expected Forward"));
        };
        prop_assert_eq!(&out.envelope, &inbound.envelope);
        prop_assert_eq!(out.message_id().expect("out id"), expected_id);
        prop_assert_eq!(out.hops.len(), 1);
        let relay_id = gate.relay_id();
        prop_assert_eq!(out.hops[0].relay.as_str(), relay_id.as_str());
        prop_assert_eq!(&out.hops[0].previous_hop, &None);
        prop_assert_eq!(gate.forwarded(), 1);

        let replay = gate.decide(&inbound, received_at.saturating_add(1));
        prop_assert!(!replay.is_forward());
        prop_assert_eq!(replay.refusal(), Some(&GateRefusal::Duplicate));
        prop_assert_eq!(GateRefusal::Duplicate.code(), "duplicate");
    }

    #[test]
    fn unauthorized_and_forged_messages_never_consume_dedupe(
        relay_seed in 1u8..=100,
        origin_seed in 101u8..=200,
        sequence in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        // Unauthorized origin.
        let mut empty_gate = RelayGate::new(&key(relay_seed), AllowlistFrontier::new());
        let valid_msg = RelayedMessage::new(signed_envelope(origin_seed, sequence, payload.clone()));
        let unauth = empty_gate.decide(&valid_msg, 2_000);
        let is_not_authorized = matches!(
            unauth,
            GateDecision::Refuse(GateRefusal::NotAuthorized { .. })
        );
        prop_assert!(is_not_authorized);
        prop_assert_eq!(empty_gate.dedupe_len(), 0);

        // Authorized origin but tampered payload.
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-1", &key_id(origin_seed));
        let mut auth_gate = RelayGate::new(&key(relay_seed), frontier);
        let mut forged = signed_envelope(origin_seed, sequence, payload);
        forged.content = ChainedContent::Inline {
            bytes: b"tampered-bytes".to_vec(),
        };
        let bad = auth_gate.decide(&RelayedMessage::new(forged), 2_001);
        prop_assert!(matches!(
            bad,
            GateDecision::Refuse(GateRefusal::InvalidEnvelope(_))
        ));
        prop_assert_eq!(auth_gate.dedupe_len(), 0);
    }

    #[test]
    fn dedupe_capacity_bounds_len_and_counts_evictions(
        capacity in 1usize..=8,
        count in 1usize..=16,
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-1", &key_id(1));
        let mut gate = RelayGate::with_dedupe_capacity(&key(7), frontier, capacity);

        for seq in 0..count {
            let seq_u64 = u64::try_from(seq).expect("seq fits u64");
            let msg = RelayedMessage::new(signed_envelope(
                1,
                seq_u64,
                vec![u8::try_from(seq).expect("seq fits u8")],
            ));
            prop_assert!(gate.decide(&msg, 2_000 + seq_u64).is_forward());
        }

        let expected_len = count.min(capacity);
        let expected_evicted =
            u64::try_from(count.saturating_sub(capacity)).expect("count fits u64");
        prop_assert_eq!(gate.dedupe_capacity(), capacity);
        prop_assert_eq!(gate.dedupe_len(), expected_len);
        prop_assert_eq!(gate.forwarded(), expected_len);
        prop_assert_eq!(gate.evicted_count(), expected_evicted);
        prop_assert_eq!(gate.dedupe_remaining(), capacity - expected_len);
        prop_assert_eq!(gate.dedupe_remaining_capacity(), capacity - expected_len);
        prop_assert_eq!(gate.is_dedupe_full(), expected_len >= capacity);
    }

    #[test]
    fn hop_cap_and_self_loop_are_refused_before_dedupe(
        max_hops in 1usize..=4,
    ) {
        let relay_seed = 70u8;
        let origin_seed = 1u8;
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-1", &key_id(origin_seed));
        let mut gate = RelayGate::with_max_hops(&key(relay_seed), frontier, max_hops);
        prop_assert_eq!(gate.max_hops(), max_hops);

        // Build a valid chain of length `max_hops` using distinct relay seeds 10..
        let cap_env = signed_envelope(origin_seed, 0, b"cap".to_vec());
        let cap_id = cap_env.message_id().expect("cap id");
        let mut hops = Vec::with_capacity(max_hops);
        let mut prev: Option<String> = None;
        for i in 0..max_hops {
            let hop_seed = 10u8 + u8::try_from(i).expect("hop index fits u8");
            let rec = HopRecord::signed(
                &key(hop_seed),
                &cap_id,
                prev.as_deref(),
                2_000 + u64::try_from(i).expect("hop index fits u64"),
            )
            .expect("sign hop");
            prev = Some(key_id(hop_seed));
            hops.push(rec);
        }
        let at_cap = RelayedMessage {
            envelope: cap_env,
            hops,
        };
        prop_assert_eq!(
            gate.decide(&at_cap, 3_000),
            GateDecision::Refuse(GateRefusal::CapReached)
        );
        prop_assert_eq!(gate.dedupe_len(), 0);

        // A 1-hop chain already containing this relay is refused as AlreadyInChain
        // (when max_hops >= 2 so it isn't caught by CapReached first; for max_hops == 1
        // relay_refusal checks AlreadyInChain before CapReached).
        let loop_env = signed_envelope(origin_seed, 1, b"loop".to_vec());
        let loop_id = loop_env.message_id().expect("loop id");
        let looped = RelayedMessage {
            envelope: loop_env,
            hops: vec![HopRecord::signed(&key(relay_seed), &loop_id, None, 2_000).expect("hop")],
        };
        let loop_decision = gate.decide(&looped, 3_001);
        prop_assert!(matches!(
            loop_decision,
            GateDecision::Refuse(GateRefusal::AlreadyInChain | GateRefusal::CapReached)
        ));
        prop_assert_eq!(gate.dedupe_len(), 0);
    }
}
