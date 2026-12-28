//! Property-based audit suite for `id_sync::chained_message` (run 20261226-151223).
//!
//! Covers origin-signed envelope verification, message-ID stability across arbitrary
//! relay hop chains, hop-chain loop/cap/linkage enforcement, `DedupeSet` bounded FIFO
//! eviction invariants, and structural boundary rejections.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    CHAINED_MESSAGE_KIND, ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet, HopRecord,
    MAX_INLINE_CONTENT_BYTES, MAX_PREDECESSORS, MAX_TEXT_BYTES, RelayRefusal, RelayedMessage,
    chain_contains_relay, check_hop_chain, relay_refusal,
};
use std::fmt::Write as _;
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn signing_key(seed: u8) -> SigningKey {
    let mut bytes = [0_u8; 32];
    bytes.fill(seed.max(1));
    SigningKey::from_bytes(&bytes)
}

fn make_inline_envelope(
    origin_seed: u8,
    group: &str,
    seq: u64,
    class: &str,
    payload: Vec<u8>,
    at: u64,
) -> ChainedEnvelope {
    ChainedEnvelope::signed(
        &signing_key(origin_seed),
        group,
        seq,
        Vec::new(),
        class,
        ChainedContent::Inline { bytes: payload },
        at,
    )
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn envelope_sign_verify_serde_roundtrip_and_message_id_stability(
        origin_seed in 1_u8..=200,
        seq in any::<u64>(),
        at in any::<u64>(),
        group in "[a-z0-9_-]{1,24}",
        class in "[a-z0-9._-]{1,24}",
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        hop_count in 0_usize..=DEFAULT_MAX_HOPS,
    ) {
        let env = make_inline_envelope(origin_seed, &group, seq, &class, payload, at);
        env.verify().unwrap();
        let id = env.message_id().unwrap();
        prop_assert_eq!(id.len(), 64);

        // JSON roundtrip preserves exact equality and message ID.
        let json = serde_json::to_string(&env).unwrap();
        let decoded: ChainedEnvelope = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert_eq!(decoded.message_id().unwrap(), id.clone());

        // Appending valid hops never changes message_id or verify_envelope.
        let mut relayed = RelayedMessage::new(env);
        for i in 0..hop_count {
            let relay_seed = u8::try_from(201 + i).unwrap();
            let hop = relayed.append_hop(&signing_key(relay_seed), at.saturating_add(1)).unwrap();
            prop_assert!(chain_contains_relay(&relayed.hops, &hop.relay));
        }
        prop_assert_eq!(relayed.message_id().unwrap(), id);
        relayed.verify_envelope().unwrap();
        relayed.check_hops().unwrap();
    }

    #[test]
    fn hop_chain_rejects_loop_and_enforces_cap(
        origin_seed in 1_u8..=100,
        relay_a in 101_u8..=150,
        relay_b in 151_u8..=200,
        at in 0_u64..1_000_000,
    ) {
        let env = make_inline_envelope(origin_seed, "grp", 1, "durable", b"hi".to_vec(), at);
        let mut relayed = RelayedMessage::new(env);
        let key_a = signing_key(relay_a);
        let key_b = signing_key(relay_b);

        let hop_a = relayed.append_hop(&key_a, at + 1).unwrap();
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &hop_a.relay, DEFAULT_MAX_HOPS),
            Some(RelayRefusal::AlreadyInChain)
        );
        // Re-appending relay_a must fail.
        prop_assert!(relayed.append_hop(&key_a, at + 2).is_err());

        // Under cap=1, a fresh relay_b hits CapReached.
        let relay_b_id = hex_encode(&key_b.verifying_key().to_bytes());
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &relay_b_id, 1),
            Some(RelayRefusal::CapReached)
        );
        // Self-hop construction is rejected.
        let msg_id = relayed.message_id().unwrap();
        prop_assert!(HopRecord::signed(&key_a, &msg_id, Some(&hop_a.relay), at + 3).is_err());
    }

    #[test]
    fn hop_chain_rejects_transplanted_hop_from_different_message(
        origin_seed in 1_u8..=100,
        relay_seed in 101_u8..=200,
        seq_a in 0_u64..10_000,
    ) {
        let env_a = make_inline_envelope(origin_seed, "grp", seq_a, "durable", b"a".to_vec(), 10);
        let env_b = make_inline_envelope(origin_seed, "grp", seq_a + 1, "durable", b"b".to_vec(), 10);
        let id_a = env_a.message_id().unwrap();
        let id_b = env_b.message_id().unwrap();
        prop_assert_ne!(&id_a, &id_b);

        let hop = HopRecord::signed(&signing_key(relay_seed), &id_a, None, 20).unwrap();
        prop_assert!(check_hop_chain(&id_a, std::slice::from_ref(&hop), DEFAULT_MAX_HOPS).is_ok());
        prop_assert!(check_hop_chain(&id_b, &[hop], DEFAULT_MAX_HOPS).is_err());
    }

    #[test]
    fn dedupe_set_bounds_capacity_and_evicts_fifo(
        cap in 0_usize..=16,
        total in 1_usize..=40,
    ) {
        let mut dedupe = DedupeSet::with_capacity(cap);
        prop_assert_eq!(dedupe.capacity(), cap);
        prop_assert!(dedupe.is_empty());

        let mut envs = Vec::with_capacity(total);
        for i in 0..total {
            let env = make_inline_envelope(
                7,
                "grp",
                u64::try_from(i).unwrap(),
                "durable",
                b"x".to_vec(),
                100,
            );
            let first = dedupe.observe(&env).unwrap();
            prop_assert!(first);
            if cap > 0 {
                // Immediate duplicate is suppressed and does not evict.
                let evicted_before = dedupe.evicted();
                prop_assert!(!dedupe.observe(&env).unwrap());
                prop_assert_eq!(dedupe.evicted(), evicted_before);
                prop_assert!(dedupe.len() <= cap);
            } else {
                prop_assert_eq!(dedupe.len(), 0);
                prop_assert_eq!(dedupe.evicted(), 0);
            }
            envs.push(env);
        }

        if cap > 0 {
            let expected_evicted = u64::try_from(total.saturating_sub(cap)).unwrap();
            prop_assert_eq!(dedupe.evicted(), expected_evicted);
            prop_assert_eq!(dedupe.len(), total.min(cap));
            // Most recent `cap` IDs remain retained.
            for env in envs.iter().skip(total.saturating_sub(cap)) {
                let id = env.message_id().unwrap();
                prop_assert!(dedupe.contains(&id));
            }
        }
    }

    #[test]
    fn tampering_sequence_breaks_envelope_verification(
        origin_seed in 1_u8..=200,
        seq in 0_u64..(u64::MAX - 1),
    ) {
        let mut env = make_inline_envelope(origin_seed, "grp", seq, "durable", b"ok".to_vec(), 5);
        env.sequence = seq + 1;
        prop_assert!(env.verify().is_err());
    }
}

#[test]
fn boundary_constants_and_structural_limits_hold() {
    assert_eq!(CHAINED_MESSAGE_KIND, "chained.message");
    let key = signing_key(3);

    // Inline content above MAX_INLINE_CONTENT_BYTES is rejected.
    let over_inline = ChainedEnvelope::signed(
        &key,
        "grp",
        1,
        Vec::new(),
        "durable",
        ChainedContent::Inline {
            bytes: vec![0_u8; MAX_INLINE_CONTENT_BYTES + 1],
        },
        1,
    );
    assert!(over_inline.is_err());

    // Text above MAX_TEXT_BYTES or empty is rejected.
    let long_group = "a".repeat(MAX_TEXT_BYTES + 1);
    assert!(
        ChainedEnvelope::signed(
            &key,
            &long_group,
            1,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: Vec::new() },
            1,
        )
        .is_err()
    );
    assert!(
        ChainedEnvelope::signed(
            &key,
            "",
            1,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: Vec::new() },
            1,
        )
        .is_err()
    );

    // Predecessors above MAX_PREDECESSORS are rejected.
    let too_many_preds: Vec<String> = (0..=MAX_PREDECESSORS)
        .map(|i| hex_encode(&[u8::try_from(i % 250 + 1).unwrap(); 32]))
        .collect();
    assert!(
        ChainedEnvelope::signed(
            &key,
            "grp",
            1,
            too_many_preds,
            "durable",
            ChainedContent::Inline { bytes: Vec::new() },
            1,
        )
        .is_err()
    );
}
