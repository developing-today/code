//! Property-based tests for `id_sync::chained_message`.
//!
//! Covers `ChainedEnvelope` signing, validation bounds, tamper sensitivity,
//! `RelayedMessage` hop-chain independence, loop/cap enforcement via
//! `relay_refusal` and `check_hop_chain`, and `DedupeSet` FIFO eviction.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;
use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    CHAINED_MESSAGE_KIND, ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet,
    MAX_INLINE_CONTENT_BYTES, MAX_PREDECESSORS, RelayRefusal, RelayedMessage, check_hop_chain,
    relay_refusal,
};
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn content_strategy() -> impl Strategy<Value = ChainedContent> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..=256)
            .prop_map(|bytes| ChainedContent::Inline { bytes }),
        (any::<[u8; 32]>(), any::<u64>()).prop_map(|(hash, size)| ChainedContent::Blob {
            hash: hex_encode(&hash),
            size,
        }),
    ]
}

#[test]
fn protocol_constants_match_contract() {
    assert_eq!(CHAINED_MESSAGE_KIND, "chained.message");
    assert_eq!(DEFAULT_MAX_HOPS, 4);
    assert_eq!(MAX_INLINE_CONTENT_BYTES, 16_384);
    assert_eq!(MAX_PREDECESSORS, 32);
}

proptest! {
    #[test]
    fn signed_envelope_verifies_round_trips_and_detects_tamper(
        seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,32}",
        class in "[a-z0-9._-]{1,24}",
        sequence in any::<u64>(),
        pred_raw in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        content in content_strategy(),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut seen = HashSet::new();
        let preds: Vec<String> = pred_raw
            .iter()
            .map(|b| hex_encode(b))
            .filter(|id| seen.insert(id.clone()))
            .collect();

        let env = ChainedEnvelope::signed(&key, &group, sequence, preds, &class, content, at).unwrap();
        prop_assert!(env.verify().is_ok());

        let msg_id = env.message_id().unwrap();
        prop_assert_eq!(msg_id.len(), 64);

        // JSON round-trip preserves equality, verification, and message ID.
        let encoded = serde_json::to_vec(&env).unwrap();
        let decoded: ChainedEnvelope = serde_json::from_slice(&encoded).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());
        prop_assert_eq!(decoded.message_id().unwrap(), msg_id);

        // Tampering any signed field breaks verification.
        let mut bad_seq = env.clone();
        bad_seq.sequence = env.sequence.wrapping_add(1);
        prop_assert!(bad_seq.verify().is_err());

        let mut bad_group = env.clone();
        bad_group.group = format!("{}-tampered", env.group);
        prop_assert!(bad_group.verify().is_err());

        let mut bad_at = env;
        bad_at.at = bad_at.at.wrapping_add(1);
        prop_assert!(bad_at.verify().is_err());
    }

    #[test]
    fn structural_bounds_and_duplicate_predecessors_rejected(
        seed in any::<[u8; 32]>(),
        dup_id in any::<[u8; 32]>(),
        extra_bytes in 1usize..=64usize,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let dup_hex = hex_encode(&dup_id);

        // Duplicate predecessor is rejected.
        prop_assert!(
            ChainedEnvelope::signed(
                &key,
                "grp",
                1,
                vec![dup_hex.clone(), dup_hex],
                "durable",
                ChainedContent::Inline { bytes: Vec::new() },
                1,
            )
            .is_err()
        , "condition must hold");

        // Inline payload over MAX_INLINE_CONTENT_BYTES is rejected.
        prop_assert!(
            ChainedEnvelope::signed(
                &key,
                "grp",
                1,
                Vec::new(),
                "durable",
                ChainedContent::Inline {
                    bytes: vec![0u8; MAX_INLINE_CONTENT_BYTES + extra_bytes],
                },
                1,
            )
            .is_err()
        , "condition must hold");

        // More than MAX_PREDECESSORS unique entries is rejected.
        let too_many_preds: Vec<String> = (0..=MAX_PREDECESSORS)
            .map(|i| {
                let mut b = [0u8; 32];
                b[..8].copy_from_slice(&(i as u64).to_be_bytes());
                hex_encode(&b)
            })
            .collect();
        prop_assert!(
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
        , "condition must hold");

        // Malformed blob hash is rejected.
        prop_assert!(
            ChainedEnvelope::signed(
                &key,
                "grp",
                1,
                Vec::new(),
                "durable",
                ChainedContent::Blob {
                    hash: "not-hex".to_owned(),
                    size: 10,
                },
                1,
            )
            .is_err()
        , "condition must hold");
    }

    #[test]
    fn relayed_message_hop_chain_invariants_loop_and_cap(
        origin_seed in any::<[u8; 32]>(),
        base_byte in 1u8..=200u8,
        received_at in 0u64..=(u64::MAX - 10),
    ) {
        let origin = SigningKey::from_bytes(&origin_seed);
        let relays: Vec<SigningKey> = (0u8..5u8)
            .map(|offset| SigningKey::from_bytes(&[base_byte.wrapping_add(offset); 32]))
            .collect();

        let env = ChainedEnvelope::signed(
            &origin,
            "grp-1",
            0,
            Vec::new(),
            "durable",
            ChainedContent::Inline {
                bytes: b"hello".to_vec(),
            },
            100,
        )
        .unwrap();
        let expected_id = env.message_id().unwrap();
        let mut relayed = RelayedMessage::new(env);
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());

        // Append DEFAULT_MAX_HOPS (4) distinct relays.
        for (idx, relay_key) in relays.iter().take(DEFAULT_MAX_HOPS).enumerate() {
            let hop = relayed
                .append_hop(relay_key, received_at + u64::try_from(idx).unwrap())
                .unwrap();
            prop_assert_eq!(relayed.message_id().unwrap(), expected_id.clone());
            prop_assert!(relayed.verify_envelope().is_ok());
            prop_assert!(relayed.check_hops().is_ok());

            // Repeating this relay is refused as AlreadyInChain.
            prop_assert_eq!(
                relay_refusal(&relayed.hops, &hop.relay, DEFAULT_MAX_HOPS),
                Some(RelayRefusal::AlreadyInChain)
            );
            prop_assert!(relayed.append_hop(relay_key, received_at + 9).is_err());
        }

        // Fifth distinct relay hits CapReached.
        let fifth_id = hex_encode(&relays[4].verifying_key().to_bytes());
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &fifth_id, DEFAULT_MAX_HOPS),
            Some(RelayRefusal::CapReached)
        );
        prop_assert!(relayed.append_hop(&relays[4], received_at + 9).is_err());

        // Corrupting a hop breaks check_hop_chain but never invalidates verify_envelope.
        relayed.hops[0].received_at = relayed.hops[0].received_at.wrapping_add(1);
        prop_assert!(check_hop_chain(&expected_id, &relayed.hops, DEFAULT_MAX_HOPS).is_err());
        prop_assert!(relayed.verify_envelope().is_ok());
    }

    #[test]
    fn dedupe_set_enforces_fifo_capacity_and_zero_capacity_mode(
        seed in any::<[u8; 32]>(),
        cap in 0usize..=6usize,
        seqs in prop::collection::vec(0u64..12u64, 0..32),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut dedupe = DedupeSet::with_capacity(cap);
        prop_assert_eq!(dedupe.capacity(), cap);

        for seq in seqs {
            let env = ChainedEnvelope::signed(
                &key,
                "grp-dedupe",
                seq,
                Vec::new(),
                "durable",
                ChainedContent::Inline { bytes: Vec::new() },
                1,
            )
            .unwrap();
            let id = env.message_id().unwrap();
            let was_present = dedupe.contains(&id);
            let evicted_before = dedupe.evicted();
            let accepted = dedupe.observe(&env).unwrap();

            if cap == 0 {
                prop_assert!(accepted);
                prop_assert_eq!(dedupe.len(), 0);
                prop_assert_eq!(dedupe.evicted(), 0);
            } else if was_present {
                prop_assert!(!accepted);
                prop_assert_eq!(dedupe.evicted(), evicted_before);
            } else {
                prop_assert!(accepted);
                prop_assert!(dedupe.contains(&id));
                prop_assert!(dedupe.len() <= cap);
            }
        }
    }
}
