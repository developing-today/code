//! Property-based integration tests for `chained_message` and strict
//! duplicate-key JSON decoding (`id_core::json_unique`) used by `id-sync`.
//!
//! Covers `ChainedEnvelope` sign/verify/message_id/JSON round-trips, field and
//! NFC normalization bounds, `HopRecord` and `RelayedMessage` chain invariants
//! (message ID invariance across hop mutation, loop/self-hop refusal, cap
//! enforcement, transplant rejection), `DedupeSet` FIFO eviction and zero-cap
//! behavior, and duplicate-key rejection in peer JSON decoding.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::json_unique::from_slice_without_duplicate_keys;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet, HopRecord,
    MAX_INLINE_CONTENT_BYTES, MAX_PREDECESSORS, MAX_TEXT_BYTES, RelayRefusal, RelayedMessage,
    chain_contains_relay, check_hop_chain, relay_refusal,
};
use proptest::prelude::*;
use std::fmt::Write as _;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn arb_content() -> impl Strategy<Value = ChainedContent> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..256)
            .prop_map(|bytes| ChainedContent::Inline { bytes }),
        (any::<[u8; 32]>(), any::<u64>()).prop_map(|(hash_bytes, size)| ChainedContent::Blob {
            hash: hex_encode(&hash_bytes),
            size,
        }),
    ]
}

fn arb_unique_predecessors() -> impl Strategy<Value = Vec<String>> {
    prop::collection::hash_set(any::<[u8; 32]>(), 0..=6)
        .prop_map(|set| set.into_iter().map(|b| hex_encode(&b)).collect())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn chained_envelope_sign_verify_json_roundtrip_and_tamper_detection(
        origin_seed in any::<[u8; 32]>(),
        group in "[a-z0-9._-]{1,32}",
        class in "[a-z0-9._-]{1,24}",
        sequence in any::<u64>(),
        predecessors in arb_unique_predecessors(),
        content in arb_content(),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&origin_seed);
        let env = ChainedEnvelope::signed(
            &key,
            &group,
            sequence,
            predecessors,
            &class,
            content,
            at,
        )
        .unwrap();

        prop_assert!(env.verify().is_ok());
        let msg_id = env.message_id().unwrap();
        prop_assert_eq!(msg_id.len(), 64);

        // Lossless JSON round-trip through strict duplicate-key-free decoder.
        let bytes = serde_json::to_vec(&env).unwrap();
        let decoded: ChainedEnvelope = from_slice_without_duplicate_keys(&bytes).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert_eq!(decoded.message_id().unwrap(), msg_id);
        prop_assert!(decoded.verify().is_ok());

        // Tampering sequence invalidates signature.
        let mut tampered = env;
        tampered.sequence = tampered.sequence.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn chained_envelope_structural_and_nfc_boundaries_rejected(
        origin_seed in any::<[u8; 32]>(),
        pred_bytes in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&origin_seed);
        let valid_content = ChainedContent::Inline { bytes: b"hi".to_vec() };

        // Empty or overlong group/class refused.
        prop_assert!(ChainedEnvelope::signed(&key, "", 0, vec![], "durable", valid_content.clone(), 1).is_err());
        prop_assert!(ChainedEnvelope::signed(&key, "grp", 0, vec![], "", valid_content.clone(), 1).is_err());
        let overlong = "a".repeat(MAX_TEXT_BYTES + 1);
        prop_assert!(ChainedEnvelope::signed(&key, &overlong, 0, vec![], "durable", valid_content.clone(), 1).is_err());
        prop_assert!(ChainedEnvelope::signed(&key, "grp", 0, vec![], &overlong, valid_content.clone(), 1).is_err());

        // Non-NFC (NFD) text is refused.
        let nfd = "e\u{0301}";
        prop_assert!(ChainedEnvelope::signed(&key, nfd, 0, vec![], "durable", valid_content.clone(), 1).is_err());
        prop_assert!(ChainedEnvelope::signed(&key, "grp", 0, vec![], nfd, valid_content.clone(), 1).is_err());

        // Duplicate predecessor refused.
        let pred_hex = hex_encode(&pred_bytes);
        prop_assert!(
            ChainedEnvelope::signed(
                &key,
                "grp",
                0,
                vec![pred_hex.clone(), pred_hex],
                "durable",
                valid_content.clone(),
                1,
            )
            .is_err()
        );

        // Over MAX_PREDECESSORS refused.
        let too_many_preds: Vec<String> = (0..=MAX_PREDECESSORS)
            .map(|i| {
                let mut b = [0_u8; 32];
                b[..8].copy_from_slice(&(i as u64).to_be_bytes());
                hex_encode(&b)
            })
            .collect();
        prop_assert!(
            ChainedEnvelope::signed(&key, "grp", 0, too_many_preds, "durable", valid_content, 1)
                .is_err()
        );

        // Over MAX_INLINE_CONTENT_BYTES refused.
        let oversized = ChainedContent::Inline {
            bytes: vec![0_u8; MAX_INLINE_CONTENT_BYTES + 1],
        };
        prop_assert!(ChainedEnvelope::signed(&key, "grp", 0, vec![], "durable", oversized, 1).is_err());

        // Malformed blob hash refused.
        let bad_blob = ChainedContent::Blob {
            hash: "not-hex".to_owned(),
            size: 10,
        };
        prop_assert!(ChainedEnvelope::signed(&key, "grp", 0, vec![], "durable", bad_blob, 1).is_err());
    }

    #[test]
    fn relayed_message_hop_chain_loop_cap_and_envelope_independence(
        origin_seed in any::<[u8; 32]>(),
        r0 in any::<[u8; 32]>(),
        r1 in any::<[u8; 32]>(),
        r2 in any::<[u8; 32]>(),
        r3 in any::<[u8; 32]>(),
        r4 in any::<[u8; 32]>(),
        other_msg_bytes in any::<[u8; 32]>(),
        base_at in 1_000_u64..10_000_000_u64,
    ) {
        let relay_seeds = [r0, r1, r2, r3, r4];
        // Ensure all 5 relays are distinct.
        let distinct_relays: std::collections::HashSet<[u8; 32]> =
            relay_seeds.iter().copied().collect();
        prop_assume!(distinct_relays.len() == 5);

        let origin = SigningKey::from_bytes(&origin_seed);
        let env = ChainedEnvelope::signed(
            &origin,
            "world-group",
            1,
            vec![],
            "durable",
            ChainedContent::Inline { bytes: b"hello".to_vec() },
            base_at,
        )
        .unwrap();
        let expected_id = env.message_id().unwrap();
        let mut relayed = RelayedMessage::new(env);
        prop_assert!(relayed.check_hops().is_ok());

        let relays: Vec<SigningKey> = relay_seeds.iter().map(SigningKey::from_bytes).collect();
        let relay_ids: Vec<String> = relays
            .iter()
            .map(|k| hex_encode(&k.verifying_key().to_bytes()))
            .collect();

        // Self-hop is refused directly by HopRecord::signed.
        prop_assert!(
            HopRecord::signed(&relays[0], &expected_id, Some(&relay_ids[0]), base_at).is_err()
        );

        // Append DEFAULT_MAX_HOPS (4) distinct hops.
        for i in 0..DEFAULT_MAX_HOPS {
            prop_assert_eq!(relay_refusal(&relayed.hops, &relay_ids[i], DEFAULT_MAX_HOPS), None);
            let hop = relayed.append_hop(&relays[i], base_at + (i as u64) + 1).unwrap();
            prop_assert!(hop.verify(&expected_id).is_ok());
            prop_assert!(chain_contains_relay(&relayed.hops, &relay_ids[i]));
            // Message ID never changes when hops are appended.
            prop_assert_eq!(relayed.message_id().unwrap(), expected_id.clone());
            prop_assert!(relayed.check_hops().is_ok());

            // Transplanting hop onto another message ID fails verification.
            let other_id = hex_encode(&other_msg_bytes);
            if other_id != expected_id {
                prop_assert!(hop.verify(&other_id).is_err());
            }
        }

        // Loop refusal for an already-seen relay.
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &relay_ids[0], DEFAULT_MAX_HOPS + 2),
            Some(RelayRefusal::AlreadyInChain)
        );
        // Cap refusal at DEFAULT_MAX_HOPS for a fresh 5th relay.
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &relay_ids[4], DEFAULT_MAX_HOPS),
            Some(RelayRefusal::CapReached)
        );
        prop_assert!(relayed.append_hop(&relays[4], base_at + 10).is_err());

        // Corrupting hops breaks check_hops, but verify_envelope still succeeds.
        relayed.hops[0].received_at = relayed.hops[0].received_at.wrapping_add(1);
        prop_assert!(check_hop_chain(&expected_id, &relayed.hops, DEFAULT_MAX_HOPS).is_err());
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert_eq!(relayed.message_id().unwrap(), expected_id);
    }

    #[test]
    fn dedupe_set_fifo_eviction_fork_separation_and_zero_capacity(
        origin_seed in any::<[u8; 32]>(),
        cap in 1_usize..=6_usize,
        count in 2_usize..=12_usize,
    ) {
        let key = SigningKey::from_bytes(&origin_seed);
        let envelopes: Vec<ChainedEnvelope> = (0..count)
            .map(|i| {
                ChainedEnvelope::signed(
                    &key,
                    "grp",
                    i as u64,
                    vec![],
                    "durable",
                    ChainedContent::Inline {
                        bytes: (i as u64).to_be_bytes().to_vec(),
                    },
                    100 + i as u64,
                )
                .unwrap()
            })
            .collect();

        // Zero capacity disables retention without panicking.
        let mut zero = DedupeSet::with_capacity(0);
        prop_assert_eq!(zero.capacity(), 0);
        for env in &envelopes {
            prop_assert!(zero.observe(env).unwrap());
            prop_assert!(zero.observe(env).unwrap());
        }
        prop_assert!(zero.is_empty());
        prop_assert_eq!(zero.evicted(), 0);

        // Positive capacity enforces FIFO eviction and never collapses distinct envelopes.
        let mut dedupe = DedupeSet::with_capacity(cap);
        prop_assert!(dedupe.is_empty());
        for env in &envelopes {
            prop_assert!(dedupe.observe(env).unwrap());
            // Immediate duplicate is suppressed and does not increment evicted.
            let evicted_before = dedupe.evicted();
            prop_assert!(!dedupe.observe(env).unwrap());
            prop_assert_eq!(dedupe.evicted(), evicted_before);
            prop_assert!(dedupe.len() <= cap);
        }
        let expected_evicted = count.saturating_sub(cap) as u64;
        prop_assert_eq!(dedupe.evicted(), expected_evicted);
        prop_assert_eq!(dedupe.len(), count.min(cap));

        // Most recent `cap` IDs remain retained; evicted oldest IDs do not.
        for (idx, env) in envelopes.iter().enumerate() {
            let id = env.message_id().unwrap();
            let should_be_present = idx >= count.saturating_sub(cap);
            prop_assert_eq!(dedupe.contains(&id), should_be_present);
        }
    }

    #[test]
    fn strict_json_duplicate_key_gate_rejects_duplicates_and_preserves_wide_ints(
        key in "[a-z][a-z0-9_]{1,12}",
        v1 in any::<u64>(),
        v2 in any::<u64>(),
    ) {
        let dup = format!(r#"{{"{key}":{v1},"{key}":{v2}}}"#);
        let err = from_slice_without_duplicate_keys::<serde_json::Value>(dup.as_bytes()).unwrap_err();
        { let err_text = format!("{err:#}"); prop_assert!(err_text.contains(&key)); }

        let nested_dup = format!(r#"{{"outer":{{"{key}":{v1},"{key}":{v2}}}}}"#);
        let nested_err =
            from_slice_without_duplicate_keys::<serde_json::Value>(nested_dup.as_bytes())
                .unwrap_err();
        { let nested_err_text = format!("{nested_err:#}"); prop_assert!(nested_err_text.contains(&key)); }

        let unique = format!(r#"{{"{key}":{v1},"max_u128":{}}}"#, u128::MAX);
        let parsed: serde_json::Value =
            from_slice_without_duplicate_keys(unique.as_bytes()).unwrap();
        prop_assert_eq!(parsed.get(&key).and_then(serde_json::Value::as_u64), Some(v1));
    }
}
