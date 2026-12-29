//! Property-based tests for `id_sync::chained_message` (#2036, #3796, #4406).

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet, HopRecord, RelayRefusal,
    RelayedMessage, chain_contains_relay, check_hop_chain, relay_refusal,
};
use proptest::prelude::*;

fn make_key(tag: u8, seed: [u8; 32]) -> SigningKey {
    let mut bytes = seed;
    bytes[0] = bytes[0].wrapping_add(tag);
    bytes[1] ^= tag;
    SigningKey::from_bytes(&bytes)
}

fn hex_hash_32(byte: u8) -> String {
    format!("{byte:02x}").repeat(32)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn proptest_chained_envelope_message_id_invariant_and_json_roundtrip(
        origin_seed in any::<[u8; 32]>(),
        hop_seed in any::<[u8; 32]>(),
        group_suffix in "[a-z0-9_-]{1,16}",
        class_suffix in "[a-z0-9_.-]{1,12}",
        sequence in any::<u64>(),
        at in any::<u64>(),
        use_blob in any::<bool>(),
        inline_bytes in prop::collection::vec(any::<u8>(), 0..=128),
        blob_byte in any::<u8>(),
        blob_size in any::<u64>(),
        hop_count in 0usize..=DEFAULT_MAX_HOPS,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let group = format!("grp-{group_suffix}");
        let class = format!("cls-{class_suffix}");
        let content = if use_blob {
            ChainedContent::Blob {
                hash: hex_hash_32(blob_byte),
                size: blob_size,
            }
        } else {
            ChainedContent::Inline { bytes: inline_bytes }
        };

        let Ok(envelope) = ChainedEnvelope::signed(
            &origin_key,
            &group,
            sequence,
            Vec::new(),
            &class,
            content,
            at,
        ) else {
            prop_assert!(false, "valid inputs must produce a signed ChainedEnvelope");
            return Ok(());
        };

        prop_assert!(envelope.verify().is_ok());
        let Ok(expected_id) = envelope.message_id() else {
            prop_assert!(false, "message_id must succeed");
            return Ok(());
        };

        let Ok(encoded) = serde_json::to_string(&envelope) else {
            prop_assert!(false, "ChainedEnvelope JSON serialize must succeed");
            return Ok(());
        };
        let Ok(decoded) = serde_json::from_str::<ChainedEnvelope>(&encoded) else {
            prop_assert!(false, "ChainedEnvelope JSON deserialize must succeed");
            return Ok(());
        };
        prop_assert_eq!(&decoded, &envelope);
        prop_assert_eq!(decoded.message_id().ok(), Some(expected_id.clone()));

        let mut relayed = RelayedMessage::new(envelope);
        prop_assert_eq!(relayed.message_id().ok(), Some(expected_id.clone()));
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());

        for idx in 0..hop_count {
            let tag = u8::try_from(idx.saturating_add(1)).unwrap_or(u8::MAX);
            let relay_key = make_key(tag, hop_seed);
            let received_at = at.saturating_add(u64::from(tag));
            let Ok(hop) = relayed.append_hop(&relay_key, received_at) else {
                prop_assert!(false, "distinct hop within DEFAULT_MAX_HOPS must append");
                return Ok(());
            };
            prop_assert!(hop.verify(&expected_id).is_ok());
            prop_assert_eq!(relayed.message_id().ok(), Some(expected_id.clone()));
            prop_assert!(relayed.verify_envelope().is_ok());
            prop_assert!(relayed.check_hops().is_ok());
        }
        prop_assert_eq!(relayed.hops.len(), hop_count);
    }

    #[test]
    fn proptest_dedupe_set_fifo_eviction_and_zero_capacity(
        origin_seed in any::<[u8; 32]>(),
        cap in 1usize..=6,
        total in 1usize..=16,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let mut set = DedupeSet::with_capacity(cap);
        let mut zero_set = DedupeSet::with_capacity(0);
        prop_assert!(set.is_empty());
        prop_assert_eq!(set.capacity(), cap);
        prop_assert_eq!(set.evicted(), 0);

        let mut envelopes = Vec::with_capacity(total);
        let mut ids = Vec::with_capacity(total);
        for seq in 0..total {
            let seq_u64 = u64::try_from(seq).unwrap_or(u64::MAX);
            let Ok(env) = ChainedEnvelope::signed(
                &origin_key,
                "grp-dedupe",
                seq_u64,
                Vec::new(),
                "durable",
                ChainedContent::Inline {
                    bytes: seq_u64.to_le_bytes().to_vec(),
                },
                seq_u64,
            ) else {
                prop_assert!(false, "signed envelope must succeed");
                return Ok(());
            };
            let Ok(id) = env.message_id() else {
                prop_assert!(false, "message_id must succeed");
                return Ok(());
            };
            prop_assert_eq!(set.observe(&env).ok(), Some(true));
            prop_assert_eq!(zero_set.observe(&env).ok(), Some(true));
            envelopes.push(env);
            ids.push(id);
        }

        let expected_len = total.min(cap);
        let expected_evicted = u64::try_from(total.saturating_sub(cap)).unwrap_or(u64::MAX);
        prop_assert_eq!(set.len(), expected_len);
        prop_assert_eq!(set.evicted(), expected_evicted);
        prop_assert!(zero_set.is_empty());
        prop_assert_eq!(zero_set.len(), 0);
        prop_assert_eq!(zero_set.evicted(), 0);

        let split = total.saturating_sub(cap);
        for id in ids.iter().take(split) {
            prop_assert!(!set.contains(id));
        }
        for (env, id) in envelopes.iter().zip(ids.iter()).skip(split) {
            prop_assert!(set.contains(id));
            prop_assert_eq!(set.observe(env).ok(), Some(false));
        }
        prop_assert_eq!(set.evicted(), expected_evicted);
    }

    #[test]
    fn proptest_hop_chain_loop_and_cap_refusal_precedence(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        max_hops in 1usize..=4,
        raw_hops in 0usize..=4,
    ) {
        let hop_count = raw_hops.min(max_hops);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let Ok(env) = ChainedEnvelope::signed(
            &origin_key,
            "grp-hops",
            1,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: b"hello".to_vec() },
            42,
        ) else {
            prop_assert!(false, "signed envelope must succeed");
            return Ok(());
        };
        let Ok(msg_id) = env.message_id() else {
            prop_assert!(false, "message_id must succeed");
            return Ok(());
        };

        let mut hops: Vec<HopRecord> = Vec::with_capacity(hop_count);
        for idx in 0..hop_count {
            let tag = u8::try_from(idx.saturating_add(1)).unwrap_or(u8::MAX);
            let relay_key = make_key(tag, relay_seed);
            let prev = hops.last().map(|h| h.relay.as_str());
            let Ok(record) = HopRecord::signed(&relay_key, &msg_id, prev, 100 + u64::from(tag)) else {
                prop_assert!(false, "HopRecord::signed must succeed");
                return Ok(());
            };
            hops.push(record);
        }

        prop_assert!(check_hop_chain(&msg_id, &hops, max_hops).is_ok());

        for hop in &hops {
            prop_assert!(chain_contains_relay(&hops, &hop.relay));
            // Loop refusal takes precedence over cap refusal even when hops.len() == max_hops.
            prop_assert_eq!(
                relay_refusal(&hops, &hop.relay, max_hops),
                Some(RelayRefusal::AlreadyInChain)
            );
        }

        let fresh_key = make_key(99, relay_seed);
        let Ok(fresh_hop) = HopRecord::signed(&fresh_key, &msg_id, None, 999) else {
            prop_assert!(false, "fresh HopRecord::signed must succeed");
            return Ok(());
        };
        if !chain_contains_relay(&hops, &fresh_hop.relay) {
            let expected = if hop_count >= max_hops {
                Some(RelayRefusal::CapReached)
            } else {
                None
            };
            prop_assert_eq!(relay_refusal(&hops, &fresh_hop.relay, max_hops), expected);
        }
    }
}
