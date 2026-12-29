#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_sync::relay_gate` (Refs #2036, #3796).

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, HopRecord, RelayRefusal, RelayedMessage,
};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};
use proptest::prelude::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn key_id(seed: u8) -> String {
    hex_bytes(&key(seed).verifying_key().to_bytes())
}

fn signed_envelope(
    origin_seed: u8,
    group: &str,
    sequence: u64,
    payload: Vec<u8>,
    timestamp: u64,
) -> ChainedEnvelope {
    ChainedEnvelope::signed(
        &key(origin_seed),
        group,
        sequence,
        Vec::new(),
        "durable",
        ChainedContent::Inline { bytes: payload },
        timestamp,
    )
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn allowlist_frontier_allow_revoke_prunes_empty_groups(
        ops in prop::collection::vec((0_u8..4, 0_u8..5, any::<bool>()), 1..40),
    ) {
        let mut frontier = AllowlistFrontier::new();
        prop_assert!(frontier.is_empty());
        prop_assert_eq!(frontier.group_count(), 0);

        let mut model = std::collections::BTreeMap::<String, std::collections::BTreeSet<String>>::new();
        for (g_idx, m_idx, is_allow) in ops {
            let group = format!("grp-{g_idx}");
            let origin = format!("orig-{m_idx}");
            if is_allow {
                frontier.allow(&group, &origin);
                model.entry(group).or_default().insert(origin);
            } else {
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

            prop_assert_eq!(frontier.is_empty(), model.is_empty());
            prop_assert_eq!(frontier.group_count(), model.len());
            for g in 0_u8..4 {
                let g_name = format!("grp-{g}");
                let expected_count = model.get(&g_name).map_or(0, std::collections::BTreeSet::len);
                prop_assert_eq!(frontier.member_count(&g_name), expected_count);
                for m in 0_u8..5 {
                    let o_name = format!("orig-{m}");
                    let expected_auth = model.get(&g_name).is_some_and(|s| s.contains(&o_name));
                    prop_assert_eq!(frontier.is_authorized(&o_name, &g_name), expected_auth);
                }
            }
        }
    }

    #[test]
    fn valid_member_forward_preserves_envelope_and_dedupes_replays(
        relay_seed in 1_u8..=80,
        origin_seed in 81_u8..=160,
        seq in 0_u64..10_000,
        payload in prop::collection::vec(any::<u8>(), 0..64),
        received_at in 1_000_u64..100_000,
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("grp-main", &key_id(origin_seed));
        let mut gate = RelayGate::new(&key(relay_seed), frontier);

        let inbound = RelayedMessage::new(signed_envelope(origin_seed, "grp-main", seq, payload, 500));
        let msg_id = inbound.message_id().unwrap();

        let decision = gate.decide(&inbound, received_at);
        prop_assert!(decision.is_forward());
        prop_assert_eq!(decision.refusal(), None);

        let GateDecision::Forward(forwarded) = decision else {
            unreachable!();
        };
        let relay_id = gate.relay_id();
        prop_assert_eq!(forwarded.message_id().unwrap(), msg_id);
        prop_assert_eq!(forwarded.envelope.clone(), inbound.envelope.clone());
        prop_assert_eq!(forwarded.hops.len(), 1);
        prop_assert_eq!(forwarded.hops[0].relay.as_str(), relay_id.as_str());
        prop_assert_eq!(forwarded.hops[0].previous_hop.clone(), None);
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);

        // Exact redelivery without our hop dedupes cleanly.
        let dup = gate.decide(&inbound, received_at.saturating_add(1));
        prop_assert!(!dup.is_forward());
        prop_assert_eq!(dup.clone(), GateDecision::Refuse(GateRefusal::Duplicate));
        prop_assert_eq!(dup.refusal().unwrap().code(), "duplicate");

        // Echo carrying our own hop reports AlreadyInChain before Duplicate.
        let echo = gate.decide(&forwarded, received_at.saturating_add(2));
        prop_assert_eq!(echo.clone(), GateDecision::Refuse(GateRefusal::AlreadyInChain));
        prop_assert_eq!(echo.refusal().unwrap().code(), "already_in_chain");
    }

    #[test]
    fn refusal_precedence_and_non_mutation_on_forged_or_unauthorized(
        relay_seed in 1_u8..=80,
        origin_seed in 81_u8..=160,
        seq in 0_u64..1_000,
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let mut gate = RelayGate::new(&key(relay_seed), AllowlistFrontier::new());

        // 1. Forged envelope refuses with InvalidEnvelope even when unauthorized.
        let mut forged = signed_envelope(origin_seed, "grp-x", seq, payload.clone(), 500);
        forged.content = ChainedContent::Inline {
            bytes: vec![0xFF, 0x00, 0xAA],
        };
        if forged.content != (ChainedContent::Inline { bytes: payload.clone() }) {
            let d = gate.decide(&RelayedMessage::new(forged), 1_000);
            prop_assert!(matches!(d, GateDecision::Refuse(GateRefusal::InvalidEnvelope(_))));
            prop_assert_eq!(d.refusal().unwrap().code(), "invalid_envelope");
            prop_assert_eq!(gate.forwarded(), 0);
        }

        // 2. Valid envelope from unauthorized origin refuses with NotAuthorized and does not consume dedupe.
        let valid = RelayedMessage::new(signed_envelope(origin_seed, "grp-x", seq, payload, 500));
        let d_unauth = gate.decide(&valid, 1_001);
        prop_assert!(matches!(
            d_unauth,
            GateDecision::Refuse(GateRefusal::NotAuthorized { .. })
        ), "expected NotAuthorized refusal");
        prop_assert_eq!(d_unauth.refusal().unwrap().code(), "not_authorized");
        prop_assert_eq!(gate.forwarded(), 0);

        // 3. Authorizing via frontier_mut lets the exact same message forward.
        gate.frontier_mut().allow("grp-x", &key_id(origin_seed));
        let d_ok = gate.decide(&valid, 1_002);
        prop_assert!(d_ok.is_forward());
        prop_assert_eq!(gate.forwarded(), 1);
    }

    #[test]
    fn hop_cap_and_bounded_dedupe_capacity_invariants(
        relay_seed in 1_u8..=50,
        origin_seed in 51_u8..=100,
        cap in 1_usize..=4,
        msg_count in 1_usize..=10,
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("grp-cap", &key_id(origin_seed));
        let mut gate = RelayGate::with_dedupe_capacity(&key(relay_seed), frontier, cap);

        prop_assert_eq!(gate.dedupe_capacity(), cap);
        prop_assert_eq!(gate.dedupe_remaining_capacity(), cap);
        prop_assert_eq!(gate.dedupe_remaining(), cap);
        prop_assert!(!gate.is_dedupe_full());

        for seq in 0..msg_count {
            let inbound = RelayedMessage::new(signed_envelope(
                origin_seed,
                "grp-cap",
                seq as u64,
                vec![seq as u8],
                100,
            ));
            let d = gate.decide(&inbound, 1_000 + seq as u64);
            prop_assert!(d.is_forward());
            prop_assert!(gate.dedupe_len() <= cap);
            prop_assert_eq!(
                gate.dedupe_len().saturating_add(gate.dedupe_remaining()),
                cap
            );
            prop_assert_eq!(gate.dedupe_remaining(), gate.dedupe_remaining_capacity());
            prop_assert_eq!(gate.is_dedupe_full(), gate.dedupe_len() >= cap);
        }

        let expected_evicted = msg_count.saturating_sub(cap) as u64;
        prop_assert_eq!(gate.evicted_count(), expected_evicted);
    }

    #[test]
    fn hop_cap_zero_or_full_chain_refuses_with_cap_reached(
        relay_seed in 1_u8..=50,
        hop1_seed in 51_u8..=100,
        origin_seed in 101_u8..=150,
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("grp-hop", &key_id(origin_seed));
        let mut gate = RelayGate::with_max_hops(&key(relay_seed), frontier, 1).with_dedupe_limit(8);
        prop_assert_eq!(gate.max_hops(), 1);
        prop_assert_eq!(gate.dedupe_capacity(), 8);

        let env = signed_envelope(origin_seed, "grp-hop", 0, b"hop-test".to_vec(), 200);
        let msg_id = RelayedMessage::new(env.clone()).message_id().unwrap();
        let hop1 = HopRecord::signed(&key(hop1_seed), &msg_id, None, 2_000).unwrap();
        let at_cap = RelayedMessage {
            envelope: env,
            hops: vec![hop1],
        };

        let d = gate.decide(&at_cap, 2_001);
        prop_assert_eq!(d.clone(), GateDecision::Refuse(GateRefusal::CapReached));
        prop_assert_eq!(d.refusal().unwrap().code(), "cap_reached");
        prop_assert_eq!(GateRefusal::from(RelayRefusal::CapReached), GateRefusal::CapReached);
        prop_assert_eq!(
            GateRefusal::from(RelayRefusal::AlreadyInChain),
            GateRefusal::AlreadyInChain
        );
        prop_assert!(!GateRefusal::CapReached.to_string().is_empty());
        prop_assert_eq!(gate.forwarded(), 0);
    }
}
