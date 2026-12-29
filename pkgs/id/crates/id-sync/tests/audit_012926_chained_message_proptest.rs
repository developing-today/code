#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::chained_message` (#2036, #3796, #4406).

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet, HopRecord,
    MAX_INLINE_CONTENT_BYTES, MAX_PREDECESSORS, MAX_TEXT_BYTES, RelayRefusal, RelayedMessage,
    chain_contains_relay, check_hop_chain, relay_refusal,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex32(byte: u8) -> String {
    format!("{byte:02x}").repeat(32)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_envelope_sign_verify_roundtrip_and_hop_independence(
        origin_seed in 1u8..40u8,
        group in "[a-z0-9_-]{1,24}",
        class in "[a-z0-9._-]{1,24}",
        sequence in any::<u64>(),
        at in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..256),
        use_blob in any::<bool>(),
        blob_byte in any::<u8>(),
        blob_size in any::<u64>(),
    ) {
        let key = signing_key(origin_seed);
        let content = if use_blob {
            ChainedContent::Blob {
                hash: hex32(blob_byte),
                size: blob_size,
            }
        } else {
            ChainedContent::Inline { bytes: payload }
        };

        let env = ChainedEnvelope::signed(&key, &group, sequence, vec![], &class, content, at).unwrap();
        env.verify().unwrap();
        let id = env.message_id().unwrap();

        // JSON round-trip preserves equality, validity, and message ID.
        let encoded = serde_json::to_vec(&env).unwrap();
        let decoded: ChainedEnvelope = serde_json::from_slice(&encoded).unwrap();
        prop_assert_eq!(&decoded, &env);
        decoded.verify().unwrap();
        prop_assert_eq!(decoded.message_id().unwrap(), id.clone());

        // Hop records live outside the envelope: appending or corrupting hops never alters
        // message_id or verify_envelope.
        let mut relayed = RelayedMessage::new(env);
        relayed.append_hop(&signing_key(100), at.saturating_add(1)).unwrap();
        prop_assert_eq!(relayed.message_id().unwrap(), id.clone());
        relayed.verify_envelope().unwrap();

        relayed.hops[0].signature = "00".repeat(64);
        prop_assert!(relayed.check_hops().is_err());
        prop_assert_eq!(relayed.message_id().unwrap(), id);
        relayed.verify_envelope().unwrap();
    }

    #[test]
    fn prop_envelope_rejects_bounds_and_duplicate_predecessors(
        origin_seed in 1u8..40u8,
        dup_byte in 1u8..=255u8,
        extra_inline in 1usize..64usize,
    ) {
        let key = signing_key(origin_seed);

        // Empty and over-bound text fields must be rejected.
        prop_assert!(ChainedEnvelope::signed(
            &key,
            "",
            1,
            vec![],
            "durable",
            ChainedContent::Inline { bytes: vec![] },
            100,
        ).is_err(), "expected the asserted condition to hold");
        let long_text = "a".repeat(MAX_TEXT_BYTES + 1);
        prop_assert!(ChainedEnvelope::signed(
            &key,
            &long_text,
            1,
            vec![],
            "durable",
            ChainedContent::Inline { bytes: vec![] },
            100,
        ).is_err(), "expected the asserted condition to hold");

        // Non-NFC text (decomposed e + combining acute) must be rejected.
        prop_assert!(ChainedEnvelope::signed(
            &key,
            "cafe\u{0301}",
            1,
            vec![],
            "durable",
            ChainedContent::Inline { bytes: vec![] },
            100,
        ).is_err(), "expected the asserted condition to hold");

        // Inline payload above MAX_INLINE_CONTENT_BYTES must be rejected.
        prop_assert!(ChainedEnvelope::signed(
            &key,
            "grp",
            1,
            vec![],
            "durable",
            ChainedContent::Inline {
                bytes: vec![0u8; MAX_INLINE_CONTENT_BYTES + extra_inline],
            },
            100,
        ).is_err(), "expected the asserted condition to hold");

        // Duplicate predecessor must be rejected.
        let pred = hex32(dup_byte);
        prop_assert!(ChainedEnvelope::signed(
            &key,
            "grp",
            1,
            vec![pred.clone(), pred],
            "durable",
            ChainedContent::Inline { bytes: vec![] },
            100,
        ).is_err(), "expected the asserted condition to hold");

        // Too many predecessors (> MAX_PREDECESSORS) must be rejected.
        let many_preds: Vec<String> = (0..=MAX_PREDECESSORS)
            .map(|i| hex32(u8::try_from(i).unwrap()))
            .collect();
        prop_assert!(ChainedEnvelope::signed(
            &key,
            "grp",
            1,
            many_preds,
            "durable",
            ChainedContent::Inline { bytes: vec![] },
            100,
        ).is_err(), "expected the asserted condition to hold");

        // Tampering signature after signing fails verify().
        let mut valid = ChainedEnvelope::signed(
            &key,
            "grp",
            1,
            vec![],
            "durable",
            ChainedContent::Inline { bytes: b"hi".to_vec() },
            100,
        )
        .unwrap();
        valid.signature = "ff".repeat(64);
        prop_assert!(valid.verify().is_err());
    }

    #[test]
    fn prop_hop_chain_append_cap_loop_and_linkage(
        origin_seed in 1u8..20u8,
        base_ts in 1_000u64..100_000u64,
    ) {
        let origin = signing_key(origin_seed);
        let env = ChainedEnvelope::signed(
            &origin,
            "grp",
            1,
            vec![],
            "durable",
            ChainedContent::Inline { bytes: b"msg".to_vec() },
            base_ts,
        )
        .unwrap();
        let msg_id = env.message_id().unwrap();
        let mut relayed = RelayedMessage::new(env);

        // Append up to DEFAULT_MAX_HOPS distinct relays.
        let mut relay_ids = Vec::new();
        for i in 0..DEFAULT_MAX_HOPS {
            let rk = signing_key(50 + u8::try_from(i).unwrap());
            let rec = relayed
                .append_hop(&rk, base_ts + u64::try_from(i + 1).unwrap())
                .unwrap();
            prop_assert!(chain_contains_relay(&relayed.hops, &rec.relay));
            relay_ids.push(rec.relay);
        }
        relayed.check_hops().unwrap();

        // Any relay already in chain gets AlreadyInChain; a fresh relay gets CapReached.
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &relay_ids[0], DEFAULT_MAX_HOPS),
            Some(RelayRefusal::AlreadyInChain)
        );
        let fresh_key = signing_key(99);
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &hex32(99), DEFAULT_MAX_HOPS),
            Some(RelayRefusal::CapReached)
        );
        prop_assert!(relayed.append_hop(&fresh_key, base_ts + 99).is_err());

        // Transplanting a valid hop record onto a different message_id fails verification.
        let other_id = hex32(origin_seed.wrapping_add(123));
        if other_id != msg_id {
            prop_assert!(relayed.hops[0].verify(&other_id).is_err());
        }

        // Breaking linkage (swapping hop 0 and hop 1) fails check_hop_chain.
        let mut swapped = relayed.hops.clone();
        swapped.swap(0, 1);
        prop_assert!(check_hop_chain(&msg_id, &swapped, DEFAULT_MAX_HOPS).is_err());

        // Self-hop record construction must fail.
        let self_relay = HopRecord::signed(
            &fresh_key,
            &msg_id,
            Some(&relayed.hops[0].relay),
            base_ts + 50,
        )
        .unwrap();
        prop_assert!(self_relay.verify(&msg_id).is_ok());
        prop_assert!(HopRecord::signed(
            &fresh_key,
            &msg_id,
            Some(&self_relay.relay),
            base_ts + 51,
        )
        .is_err());
    }

    #[test]
    fn prop_dedupe_set_fifo_eviction_and_zero_capacity(
        cap in 1usize..=8usize,
        total in 1usize..=16usize,
    ) {
        let key = signing_key(7);
        let mut set = DedupeSet::with_capacity(cap);
        prop_assert_eq!(set.capacity(), cap);
        prop_assert!(set.is_empty());

        let mut envelopes = Vec::with_capacity(total);
        for seq in 0..total {
            let env = ChainedEnvelope::signed(
                &key,
                "grp",
                u64::try_from(seq).unwrap(),
                vec![],
                "durable",
                ChainedContent::Inline { bytes: vec![u8::try_from(seq).unwrap()] },
                1_000 + u64::try_from(seq).unwrap(),
            )
            .unwrap();
            prop_assert!(set.observe(&env).unwrap());
            // Immediate duplicate must be suppressed without changing eviction count.
            let ev_before = set.evicted();
            prop_assert!(!set.observe(&env).unwrap());
            prop_assert_eq!(set.evicted(), ev_before);
            envelopes.push(env);
        }

        let expected_len = total.min(cap);
        let expected_evicted = u64::try_from(total.saturating_sub(cap)).unwrap();
        prop_assert_eq!(set.len(), expected_len);
        prop_assert_eq!(set.evicted(), expected_evicted);

        // Newest `expected_len` envelopes remain retained; older ones were evicted FIFO.
        let split = total.saturating_sub(cap);
        for (i, env) in envelopes.iter().enumerate() {
            let id = env.message_id().unwrap();
            prop_assert_eq!(set.contains(&id), i >= split);
        }

        // Zero-capacity set never retains or suppresses.
        let mut zero = DedupeSet::with_capacity(0);
        prop_assert!(zero.observe(&envelopes[0]).unwrap());
        prop_assert!(zero.observe(&envelopes[0]).unwrap());
        prop_assert_eq!(zero.len(), 0);
        prop_assert_eq!(zero.evicted(), 0);
    }
}
