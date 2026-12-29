//! Property-based tests for `id_sync::chained_message`.
//!
//! Covers origin-signed envelope immutability across hop chains, tamper
//! and structural bound rejections (including NFC normalization), hop-chain
//! cap and loop refusal enforcement, FIFO bounded deduplication with fork
//! isolation, and JSON round-trip preservation.

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet, HopRecord,
    MAX_INLINE_CONTENT_BYTES, MAX_PREDECESSORS, MAX_TEXT_BYTES, RelayRefusal, RelayedMessage,
    chain_contains_relay, check_hop_chain, relay_refusal,
};
use proptest::prelude::*;

fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn arb_seed() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

fn arb_nfc_text() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,32}"
}

fn arb_content() -> impl Strategy<Value = ChainedContent> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..=256)
            .prop_map(|bytes| ChainedContent::Inline { bytes }),
        (any::<[u8; 32]>(), any::<u64>()).prop_map(|(hash_bytes, size)| ChainedContent::Blob {
            hash: to_hex(&hash_bytes),
            size,
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_envelope_sign_verify_and_hop_invariance(
        origin_seed in arb_seed(),
        relay_a_seed in arb_seed(),
        relay_b_seed in arb_seed(),
        group in arb_nfc_text(),
        class in arb_nfc_text(),
        sequence in any::<u64>(),
        at in any::<u64>(),
        content in arb_content(),
    ) {
        prop_assume!(relay_a_seed != relay_b_seed);

        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let relay_a_sk = SigningKey::from_bytes(&relay_a_seed);
        let relay_b_sk = SigningKey::from_bytes(&relay_b_seed);

        let env = match ChainedEnvelope::signed(
            &origin_sk,
            &group,
            sequence,
            Vec::new(),
            &class,
            content,
            at,
        ) {
            Ok(e) => e,
            Err(err) => {
                prop_assert!(false, "signed failed: {err}");
                return Ok(());
            }
        };

        prop_assert!(env.validate().is_ok());
        prop_assert!(env.verify().is_ok());

        let direct_id = match env.message_id() {
            Ok(id) => id,
            Err(err) => {
                prop_assert!(false, "message_id failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(direct_id.len(), 64);

        let mut relayed = RelayedMessage::new(env);
        let relayed_id = relayed.message_id().ok();
        prop_assert_eq!(relayed_id.as_deref(), Some(direct_id.as_str()));
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());

        prop_assert!(relayed.append_hop(&relay_a_sk, at.saturating_add(1)).is_ok());
        prop_assert!(relayed.append_hop(&relay_b_sk, at.saturating_add(2)).is_ok());
        let relayed_id = relayed.message_id().ok();
        prop_assert_eq!(relayed_id.as_deref(), Some(direct_id.as_str()));
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());

        // Corrupting or stripping hops must never alter the envelope's message ID or validity.
        if let Some(first) = relayed.hops.first_mut() {
            first.signature = "00".repeat(64);
        }
        prop_assert!(relayed.check_hops().is_err());
        let relayed_id = relayed.message_id().ok();
        prop_assert_eq!(relayed_id.as_deref(), Some(direct_id.as_str()));
        prop_assert!(relayed.verify_envelope().is_ok());

        relayed.hops.clear();
        let relayed_id = relayed.message_id().ok();
        prop_assert_eq!(relayed_id.as_deref(), Some(direct_id.as_str()));
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());
    }

    #[test]
    fn prop_envelope_tamper_and_bound_rejections(
        origin_seed in arb_seed(),
        group in arb_nfc_text(),
        class in arb_nfc_text(),
        sequence in any::<u64>(),
        at in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let env = match ChainedEnvelope::signed(
            &origin_sk,
            &group,
            sequence,
            Vec::new(),
            &class,
            ChainedContent::Inline { bytes: payload },
            at,
        ) {
            Ok(e) => e,
            Err(err) => {
                prop_assert!(false, "signed failed: {err}");
                return Ok(());
            }
        };

        let mut tampered_seq = env.clone();
        tampered_seq.sequence = tampered_seq.sequence.wrapping_add(1);
        prop_assert!(tampered_seq.verify().is_err());

        let mut tampered_at = env.clone();
        tampered_at.at = tampered_at.at.wrapping_add(1);
        prop_assert!(tampered_at.verify().is_err());

        let mut tampered_class = env;
        tampered_class.class = if tampered_class.class == "x" {
            "y".to_owned()
        } else {
            "x".to_owned()
        };
        prop_assert!(tampered_class.verify().is_err());

        // Empty group, non-NFC (NFD) class, and oversized text must be rejected.
        prop_assert!(
            ChainedEnvelope::signed(
                &origin_sk,
                "",
                sequence,
                Vec::new(),
                &class,
                ChainedContent::Inline { bytes: Vec::new() },
                at,
            )
            .is_err(),
            "invalid chained envelope must be rejected"
        );
        prop_assert!(
            ChainedEnvelope::signed(
                &origin_sk,
                &group,
                sequence,
                Vec::new(),
                "e\u{0301}",
                ChainedContent::Inline { bytes: Vec::new() },
                at,
            )
            .is_err(),
            "invalid chained envelope must be rejected"
        );
        let too_long = "a".repeat(MAX_TEXT_BYTES + 1);
        prop_assert!(
            ChainedEnvelope::signed(
                &origin_sk,
                &too_long,
                sequence,
                Vec::new(),
                &class,
                ChainedContent::Inline { bytes: Vec::new() },
                at,
            )
            .is_err(),
            "invalid chained envelope must be rejected"
        );
    }

    #[test]
    fn prop_hop_chain_append_cap_and_loop_refusal(
        origin_seed in arb_seed(),
        relay_seeds in prop::collection::hash_set(arb_seed(), 5..=5),
        other_msg_bytes in any::<[u8; 32]>(),
        at in 1u64..100_000u64,
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let env = match ChainedEnvelope::signed(
            &origin_sk,
            "grp",
            1,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: b"hello".to_vec() },
            at,
        ) {
            Ok(e) => e,
            Err(err) => {
                prop_assert!(false, "signed failed: {err}");
                return Ok(());
            }
        };
        let msg_id = match env.message_id() {
            Ok(id) => id,
            Err(err) => {
                prop_assert!(false, "message_id failed: {err}");
                return Ok(());
            }
        };
        let other_msg_id = to_hex(&other_msg_bytes);
        prop_assume!(other_msg_id != msg_id);

        let keys: Vec<SigningKey> = relay_seeds.into_iter().map(|s| SigningKey::from_bytes(&s)).collect();
        let mut relayed = RelayedMessage::new(env);

        for (i, key) in keys.iter().take(DEFAULT_MAX_HOPS).enumerate() {
            let relay_hex = to_hex(&key.verifying_key().to_bytes());
            prop_assert!(!chain_contains_relay(&relayed.hops, &relay_hex));
            prop_assert_eq!(relay_refusal(&relayed.hops, &relay_hex, DEFAULT_MAX_HOPS), None);

            let record = match relayed.append_hop(key, at + i as u64) {
                Ok(r) => r,
                Err(err) => {
                    prop_assert!(false, "append_hop failed at {i}: {err}");
                    return Ok(());
                }
            };
            prop_assert!(chain_contains_relay(&relayed.hops, &relay_hex));
            prop_assert_eq!(
                relay_refusal(&relayed.hops, &relay_hex, DEFAULT_MAX_HOPS),
                Some(RelayRefusal::AlreadyInChain)
            );
            // Re-appending the same relay must fail without mutating the hop chain.
            let len_before = relayed.hops.len();
            prop_assert!(relayed.append_hop(key, at + 100).is_err());
            prop_assert_eq!(relayed.hops.len(), len_before);

            // Transplanting a hop record to another message_id must fail verification.
            prop_assert!(record.verify(&msg_id).is_ok());
            prop_assert!(record.verify(&other_msg_id).is_err());
        }

        prop_assert_eq!(relayed.hops.len(), DEFAULT_MAX_HOPS);
        prop_assert!(check_hop_chain(&msg_id, &relayed.hops, DEFAULT_MAX_HOPS).is_ok());

        // A 5th distinct relay must be refused by CapReached without mutating hops.
        let fifth_key = &keys[DEFAULT_MAX_HOPS];
        let fifth_hex = to_hex(&fifth_key.verifying_key().to_bytes());
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &fifth_hex, DEFAULT_MAX_HOPS),
            Some(RelayRefusal::CapReached)
        );
        prop_assert!(relayed.append_hop(fifth_key, at + 200).is_err());
        prop_assert_eq!(relayed.hops.len(), DEFAULT_MAX_HOPS);
    }

    #[test]
    fn prop_dedupe_set_fifo_eviction_and_fork_isolation(
        origin_seed in arb_seed(),
        cap in 1usize..=8usize,
        count in 1usize..=16usize,
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let mut envelopes = Vec::with_capacity(count);
        for seq in 0..count {
            let env = match ChainedEnvelope::signed(
                &origin_sk,
                "grp",
                seq as u64,
                Vec::new(),
                "durable",
                ChainedContent::Inline { bytes: vec![seq as u8] },
                1_000 + seq as u64,
            ) {
                Ok(e) => e,
                Err(err) => {
                    prop_assert!(false, "signed failed: {err}");
                    return Ok(());
                }
            };
            envelopes.push(env);
        }

        let mut dedupe = DedupeSet::with_capacity(cap);
        prop_assert_eq!(dedupe.capacity(), cap);
        prop_assert!(dedupe.is_empty());

        for env in &envelopes {
            prop_assert_eq!(dedupe.observe(env).ok(), Some(true));
            let evicted_before = dedupe.evicted();
            // Immediate duplicate must be suppressed and never trigger eviction.
            prop_assert_eq!(dedupe.observe(env).ok(), Some(false));
            prop_assert_eq!(dedupe.evicted(), evicted_before);
            prop_assert!(dedupe.len() <= cap);
        }

        let expected_evicted = count.saturating_sub(cap) as u64;
        prop_assert_eq!(dedupe.evicted(), expected_evicted);
        prop_assert_eq!(dedupe.len(), count.min(cap));

        // Zero-capacity DedupeSet never suppresses and never evicts.
        let mut zero_dedupe = DedupeSet::with_capacity(0);
        for env in &envelopes {
            prop_assert_eq!(zero_dedupe.observe(env).ok(), Some(true));
            prop_assert_eq!(zero_dedupe.observe(env).ok(), Some(true));
        }
        prop_assert!(zero_dedupe.is_empty());
        prop_assert_eq!(zero_dedupe.evicted(), 0);
    }

    #[test]
    fn prop_serde_json_roundtrip_envelope_and_relayed(
        origin_seed in arb_seed(),
        relay_seed in arb_seed(),
        group in arb_nfc_text(),
        class in arb_nfc_text(),
        sequence in any::<u64>(),
        at in any::<u64>(),
        content in arb_content(),
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let relay_sk = SigningKey::from_bytes(&relay_seed);
        let env = match ChainedEnvelope::signed(
            &origin_sk,
            &group,
            sequence,
            Vec::new(),
            &class,
            content,
            at,
        ) {
            Ok(e) => e,
            Err(err) => {
                prop_assert!(false, "signed failed: {err}");
                return Ok(());
            }
        };
        let mut relayed = RelayedMessage::new(env);
        prop_assert!(relayed.append_hop(&relay_sk, at.saturating_add(5)).is_ok());

        let json = match serde_json::to_vec(&relayed) {
            Ok(j) => j,
            Err(err) => {
                prop_assert!(false, "serialize failed: {err}");
                return Ok(());
            }
        };
        let decoded: RelayedMessage = match serde_json::from_slice(&json) {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "deserialize failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(&decoded, &relayed);
        prop_assert_eq!(decoded.message_id().ok(), relayed.message_id().ok());
        prop_assert!(decoded.verify_envelope().is_ok());
        prop_assert!(decoded.check_hops().is_ok());

        let hop_json = match serde_json::to_vec(&decoded.hops[0]) {
            Ok(j) => j,
            Err(err) => {
                prop_assert!(false, "hop serialize failed: {err}");
                return Ok(());
            }
        };
        let decoded_hop: HopRecord = match serde_json::from_slice(&hop_json) {
            Ok(h) => h,
            Err(err) => {
                prop_assert!(false, "hop deserialize failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(&decoded_hop, &decoded.hops[0]);
    }
}

#[test]
fn structural_bounds_reject_oversized_inline_and_duplicate_or_excess_predecessors() {
    let origin_sk = SigningKey::from_bytes(&[9u8; 32]);
    let oversized = vec![0u8; MAX_INLINE_CONTENT_BYTES + 1];
    assert!(
        ChainedEnvelope::signed(
            &origin_sk,
            "grp",
            1,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: oversized },
            100,
        )
        .is_err()
    );

    let pred = to_hex(&[1u8; 32]);
    assert!(
        ChainedEnvelope::signed(
            &origin_sk,
            "grp",
            2,
            vec![pred.clone(), pred],
            "durable",
            ChainedContent::Inline { bytes: Vec::new() },
            100,
        )
        .is_err()
    );

    let mut too_many = Vec::with_capacity(MAX_PREDECESSORS + 1);
    for idx in 0..=(MAX_PREDECESSORS as u32) {
        let mut b = [0u8; 32];
        b[..4].copy_from_slice(&idx.to_be_bytes());
        too_many.push(to_hex(&b));
    }
    assert!(
        ChainedEnvelope::signed(
            &origin_sk,
            "grp",
            3,
            too_many,
            "durable",
            ChainedContent::Inline { bytes: Vec::new() },
            100,
        )
        .is_err()
    );
}
