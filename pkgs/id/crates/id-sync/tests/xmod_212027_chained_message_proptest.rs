//! Property-based invariants for [`id_sync::chained_message`]
//! (`#3796`, `#2036`, `#4406`, `#20785`).
//!
//! Covers:
//! - `ChainedEnvelope` signing, strict verification, JSON round-trip, stable
//!   `message_id` invariance, and tamper rejection.
//! - Content and text bounds (`MAX_INLINE_CONTENT_BYTES`, `MAX_TEXT_BYTES`,
//!   `MAX_PREDECESSORS`, and 64-char hex blob hashes).
//! - `RelayedMessage` hop-chain linkage, envelope independence from hop
//!   corruption, `relay_refusal` loop/cap priority, and `check_hop_chain`
//!   enforcement (`DEFAULT_MAX_HOPS`, `MAX_HOPS`, self-hop refusal).
//! - `DedupeSet` bounded FIFO eviction, zero-capacity pass-through, and
//!   fork separation across distinct signed envelopes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn hex_64(byte: u8) -> String {
    let mut out = String::with_capacity(64);
    for _ in 0..32 {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn chained_envelope_sign_verify_json_roundtrip_and_tamper_rejection(
        seed in 1u8..=200u8,
        group in "[a-z][a-z0-9._-]{0,24}",
        class in "[a-z][a-z0-9._-]{0,24}",
        sequence in any::<u64>(),
        at in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let key = signing_key(seed);
        let env = ChainedEnvelope::signed(
            &key,
            &group,
            sequence,
            Vec::new(),
            &class,
            ChainedContent::Inline { bytes: payload },
            at,
        )
        .unwrap();

        prop_assert!(env.verify().is_ok());
        let id = env.message_id().unwrap();
        prop_assert_eq!(id.len(), 64);

        let wire = serde_json::to_vec(&env).unwrap();
        let decoded: ChainedEnvelope = serde_json::from_slice(&wire).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());
        prop_assert_eq!(decoded.message_id().unwrap(), id);

        let mut tampered_seq = env.clone();
        tampered_seq.sequence = tampered_seq.sequence.wrapping_add(1);
        prop_assert!(tampered_seq.verify().is_err());

        let mut tampered_at = env;
        tampered_at.at = tampered_at.at.wrapping_add(1);
        prop_assert!(tampered_at.verify().is_err());
    }

    #[test]
    fn chained_envelope_blob_and_structural_caps(
        seed in 1u8..=200u8,
        blob_byte in any::<u8>(),
        blob_size in any::<u64>(),
        at in any::<u64>(),
    ) {
        let key = signing_key(seed);
        let valid_blob = ChainedEnvelope::signed(
            &key,
            "grp",
            1,
            Vec::new(),
            "post",
            ChainedContent::Blob {
                hash: hex_64(blob_byte),
                size: blob_size,
            },
            at,
        );
        prop_assert!(valid_blob.is_ok());
        prop_assert!(valid_blob.unwrap().verify().is_ok());

        // Oversized inline content is rejected.
        let oversized_inline = ChainedEnvelope::signed(
            &key,
            "grp",
            2,
            Vec::new(),
            "post",
            ChainedContent::Inline {
                bytes: vec![0xAA; MAX_INLINE_CONTENT_BYTES + 1],
            },
            at,
        );
        prop_assert!(oversized_inline.is_err());

        // Empty or over-length group/class rejected.
        let long_text = "a".repeat(MAX_TEXT_BYTES + 1);
        prop_assert!(
            ChainedEnvelope::signed(
                &key,
                "",
                3,
                Vec::new(),
                "post",
                ChainedContent::Inline { bytes: Vec::new() },
                at,
            )
            .is_err()
        , "expected Err");
        prop_assert!(
            ChainedEnvelope::signed(
                &key,
                &long_text,
                3,
                Vec::new(),
                "post",
                ChainedContent::Inline { bytes: Vec::new() },
                at,
            )
            .is_err()
        , "expected Err");
        prop_assert!(
            ChainedEnvelope::signed(
                &key,
                "grp",
                3,
                Vec::new(),
                &long_text,
                ChainedContent::Inline { bytes: Vec::new() },
                at,
            )
            .is_err()
        , "expected Err");

        // Exceeding MAX_PREDECESSORS is rejected.
        let too_many_preds: Vec<String> = (0..=MAX_PREDECESSORS)
            .map(|idx| hex_64(u8::try_from(idx % 256).unwrap()))
            .collect();
        prop_assert!(
            ChainedEnvelope::signed(
                &key,
                "grp",
                4,
                too_many_preds,
                "post",
                ChainedContent::Inline { bytes: Vec::new() },
                at,
            )
            .is_err()
        , "expected Err");
    }

    #[test]
    fn relayed_message_hops_preserve_envelope_identity_and_isolate_hop_corruption(
        origin_seed in 1u8..=50u8,
        hop_count in 1usize..=DEFAULT_MAX_HOPS,
        base_ts in 1_000u64..1_000_000u64,
    ) {
        let origin_key = signing_key(origin_seed);
        let env = ChainedEnvelope::signed(
            &origin_key,
            "mesh.group",
            7,
            Vec::new(),
            "note",
            ChainedContent::Inline {
                bytes: b"hello".to_vec(),
            },
            base_ts,
        )
        .unwrap();
        let expected_id = env.message_id().unwrap();

        let mut relayed = RelayedMessage::new(env);
        prop_assert!(relayed.check_hops().is_ok());

        for idx in 0..hop_count {
            let relay_seed = u8::try_from(100 + idx).unwrap();
            let relay_key = signing_key(relay_seed);
            let ts = base_ts.saturating_add(u64::try_from(idx + 1).unwrap());
            let hop = relayed.append_hop(&relay_key, ts).unwrap();
            prop_assert!(chain_contains_relay(&relayed.hops, &hop.relay));
            prop_assert_eq!(relayed.message_id().unwrap(), expected_id.clone());
            prop_assert!(relayed.verify_envelope().is_ok());
            prop_assert!(relayed.check_hops().is_ok());
        }

        // Corrupting a hop record breaks hop validation, never the origin envelope.
        relayed.hops[0].received_at = relayed.hops[0].received_at.wrapping_add(1);
        prop_assert!(relayed.check_hops().is_err());
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert_eq!(relayed.message_id().unwrap(), expected_id);
    }

    #[test]
    fn relay_refusal_and_self_hop_rejection_invariants(
        origin_seed in 1u8..=50u8,
        hop_count in 1usize..=DEFAULT_MAX_HOPS,
        max_hops in 0usize..=DEFAULT_MAX_HOPS,
        base_ts in 1_000u64..100_000u64,
    ) {
        let origin_key = signing_key(origin_seed);
        let env = ChainedEnvelope::signed(
            &origin_key,
            "grp",
            1,
            Vec::new(),
            "msg",
            ChainedContent::Inline { bytes: vec![1, 2] },
            base_ts,
        )
        .unwrap();
        let mid = env.message_id().unwrap();

        let mut relayed = RelayedMessage::new(env);
        for idx in 0..hop_count {
            let relay_key = signing_key(u8::try_from(150 + idx).unwrap());
            relayed.append_hop(&relay_key, base_ts + u64::try_from(idx).unwrap()).unwrap();
        }

        // Loop refusal takes precedence over cap refusal for a relay already in chain.
        let existing_relay = relayed.hops[0].relay.clone();
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &existing_relay, max_hops),
            Some(RelayRefusal::AlreadyInChain)
        );

        // Fresh relay is refused iff hops.len() >= max_hops.
        let fresh_relay = hex_64(0xFF);
        let expected_fresh = if relayed.hops.len() >= max_hops {
            Some(RelayRefusal::CapReached)
        } else {
            None
        };
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &fresh_relay, max_hops),
            expected_fresh
        );

        // check_hop_chain matches max_hops boundary.
        let chain_ok = check_hop_chain(&mid, &relayed.hops, max_hops).is_ok();
        prop_assert_eq!(chain_ok, relayed.hops.len() <= max_hops);

        // Self-hop (previous_hop == own relay) is always refused.
        let self_key = signing_key(220);
        let self_hex = relayed.hops[0].relay.as_str();
        let own_key_for_first = signing_key(150);
        prop_assert!(
            HopRecord::signed(&own_key_for_first, &mid, Some(self_hex), base_ts + 99).is_err()
        );
        prop_assert!(HopRecord::signed(&self_key, &mid, None, base_ts + 99).is_ok());
    }

    #[test]
    fn dedupe_set_bounded_fifo_and_fork_separation(
        cap in 0usize..=8usize,
        count in 1usize..=16usize,
        seed in 1u8..=100u8,
    ) {
        let key = signing_key(seed);
        let mut set = DedupeSet::with_capacity(cap);
        prop_assert_eq!(set.capacity(), cap);
        prop_assert!(set.is_empty());

        let mut last_env = None;
        for idx in 0..count {
            // Same origin & sequence (fork) but distinct inline content => distinct message_id.
            let env = ChainedEnvelope::signed(
                &key,
                "fork-grp",
                42,
                Vec::new(),
                "fork",
                ChainedContent::Inline {
                    bytes: vec![u8::try_from(idx).unwrap()],
                },
                10_000,
            )
            .unwrap();
            let first = set.observe(&env).unwrap();
            prop_assert!(first);
            last_env = Some(env);
        }

        if cap == 0 {
            prop_assert_eq!(set.len(), 0);
            prop_assert_eq!(set.evicted(), 0);
            // Zero-capacity set never suppresses re-observation.
            let again = set.observe(last_env.as_ref().unwrap()).unwrap();
            prop_assert!(again);
        } else {
            let expected_len = count.min(cap);
            let expected_evicted = u64::try_from(count.saturating_sub(cap)).unwrap();
            prop_assert_eq!(set.len(), expected_len);
            prop_assert_eq!(set.evicted(), expected_evicted);

            let last = last_env.as_ref().unwrap();
            let last_id = last.message_id().unwrap();
            prop_assert!(set.contains(&last_id));
            prop_assert!(!set.observe(last).unwrap());
        }
    }
}
