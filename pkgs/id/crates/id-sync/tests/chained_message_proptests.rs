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
use id_sync::chained_message::HopRecord;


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

fn pred_id_strategy() -> impl Strategy<Value = String> {
    prop::array::uniform32(any::<u8>()).prop_map(|bytes| hex_encode(&bytes))
}

proptest! {
    #[test]
    fn signed_chained_envelope_verifies_for_inline_and_blob_and_formats_debug_body(
        seed in prop::array::uniform32(any::<u8>()),
        group in text_strategy(),
        class in text_strategy(),
        sequence in any::<u64>(),
        at in any::<u64>(),
        inline_bytes in prop::collection::vec(any::<u8>(), 0..128),
        blob_hash_bytes in prop::array::uniform32(any::<u8>()),
        blob_size in any::<u64>(),
        use_blob in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let content = if use_blob {
            ChainedContent::Blob {
                hash: hex_encode(&blob_hash_bytes),
                size: blob_size,
            }
        } else {
            ChainedContent::Inline {
                bytes: inline_bytes,
            }
        };

        let Ok(env) = ChainedEnvelope::signed(
            &key,
            &group,
            sequence,
            Vec::new(),
            &class,
            content,
            at,
        ) else {
            return Err(TestCaseError::fail("ChainedEnvelope::signed failed"));
        };

        prop_assert!(env.verify().is_ok());

        // Exercise Debug on ChainedSignedBody (missing_debug_implementations).
        let body = env.body();
        let debug_repr = format!("{body:?}");
        prop_assert!(debug_repr.contains("ChainedSignedBody"));

        // message_id is deterministic and 64 lowercase hex chars.
        let Ok(id_a) = env.message_id() else {
            return Err(TestCaseError::fail("message_id failed"));
        };
        let Ok(id_b) = env.message_id() else {
            return Err(TestCaseError::fail("second message_id failed"));
        };
        prop_assert_eq!(&id_a, &id_b);
        prop_assert_eq!(id_a.len(), 64);
        prop_assert!(
            id_a.bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        );

        // Serde JSON round-trip preserves equality, message_id, and verification.
        let Ok(raw) = serde_json::to_vec(&env) else {
            return Err(TestCaseError::fail("ChainedEnvelope serialize failed"));
        };
        let Ok(decoded) = serde_json::from_slice::<ChainedEnvelope>(&raw) else {
            return Err(TestCaseError::fail("ChainedEnvelope deserialize failed"));
        };
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());
        let Ok(decoded_id) = decoded.message_id() else {
            return Err(TestCaseError::fail("decoded message_id failed"));
        };
        prop_assert_eq!(decoded_id, id_a);
    }

    #[test]
    fn structural_bounds_reject_oversized_inline_duplicate_preds_and_bad_blob_hash(
        seed in prop::array::uniform32(any::<u8>()),
        group in text_strategy(),
        class in text_strategy(),
        dup_pred in pred_id_strategy(),
        bad_hash in "[g-zG-Z _!]{1,40}",
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);

        // Inline payload exceeding MAX_INLINE_CONTENT_BYTES fails closed.
        let oversized = ChainedContent::Inline {
            bytes: vec![0xAA; MAX_INLINE_CONTENT_BYTES + 1],
        };
        prop_assert!(
            ChainedEnvelope::signed(&key, &group, 1, Vec::new(), &class, oversized, at).is_err()
        );

        // Duplicate predecessor fails closed.
        let ok_content = ChainedContent::Inline { bytes: vec![1, 2, 3] };
        prop_assert!(
            ChainedEnvelope::signed(
                &key,
                &group,
                1,
                vec![dup_pred.clone(), dup_pred],
                &class,
                ok_content.clone(),
                at,
            )
            .is_err()
        );

        // Exceeding MAX_PREDECESSORS fails closed.
        let mut too_many = Vec::with_capacity(MAX_PREDECESSORS + 1);
        for idx in 0..=MAX_PREDECESSORS {
            let mut buf = [0u8; 32];
            let le = idx.to_le_bytes();
            buf[..le.len()].copy_from_slice(&le);
            too_many.push(hex_encode(&buf));
        }
        prop_assert!(
            ChainedEnvelope::signed(&key, &group, 1, too_many, &class, ok_content, at).is_err()
        );

        // Malformed blob hash fails closed.
        let bad_blob = ChainedContent::Blob {
            hash: bad_hash,
            size: 16,
        };
        prop_assert!(
            ChainedEnvelope::signed(&key, &group, 1, Vec::new(), &class, bad_blob, at).is_err()
        );
    }

    #[test]
    fn hop_record_binds_message_id_rejects_self_hop_and_keeps_envelope_independent(
        origin_seed in prop::array::uniform32(any::<u8>()),
        relay_a_seed in prop::array::uniform32(any::<u8>()),
        relay_b_seed in prop::array::uniform32(any::<u8>()),
        other_msg_bytes in prop::array::uniform32(any::<u8>()),
        group in text_strategy(),
        class in text_strategy(),
        at in any::<u64>(),
        hop_at in any::<u64>(),
    ) {
        prop_assume!(relay_a_seed != relay_b_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_a = SigningKey::from_bytes(&relay_a_seed);
        let relay_b = SigningKey::from_bytes(&relay_b_seed);
        let relay_a_hex = hex_encode(&relay_a.verifying_key().to_bytes());
        let relay_b_hex = hex_encode(&relay_b.verifying_key().to_bytes());
        prop_assume!(relay_a_hex != relay_b_hex);

        let Ok(env) = ChainedEnvelope::signed(
            &origin_key,
            &group,
            0,
            Vec::new(),
            &class,
            ChainedContent::Inline {
                bytes: vec![4, 5, 6],
            },
            at,
        ) else {
            return Err(TestCaseError::fail("ChainedEnvelope::signed failed"));
        };
        let Ok(msg_id) = env.message_id() else {
            return Err(TestCaseError::fail("message_id failed"));
        };
        let other_msg_id = hex_encode(&other_msg_bytes);
        prop_assume!(other_msg_id != msg_id);

        // Self-hop (previous_hop == self) is refused at sign time.
        prop_assert!(
            HopRecord::signed(&relay_a, &msg_id, Some(&relay_a_hex), hop_at).is_err()
        );

        // Valid hop verifies for its message_id, exercises HopSignedBody Debug,
        // and fails if transplanted onto a different message_id.
        let Ok(hop) = HopRecord::signed(&relay_a, &msg_id, None, hop_at) else {
            return Err(TestCaseError::fail("HopRecord::signed failed"));
        };
        let hop_body = hop.body(&msg_id);
        let debug_repr = format!("{hop_body:?}");
        prop_assert!(debug_repr.contains("HopSignedBody"));
        prop_assert!(hop.verify(&msg_id).is_ok());
        prop_assert!(hop.verify(&other_msg_id).is_err());

        // RelayedMessage envelope verification and message_id are independent of hops.
        let mut relayed = RelayedMessage::new(env);
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());
        prop_assert!(relayed.append_hop(&relay_a, hop_at).is_ok());
        prop_assert!(relayed.append_hop(&relay_b, hop_at.saturating_add(1)).is_ok());
        prop_assert!(relayed.check_hops().is_ok());
        // Loop detection: relay_a cannot append a second hop.
        prop_assert!(relayed.append_hop(&relay_a, hop_at.saturating_add(2)).is_err());
        prop_assert!(relayed.hops.len() <= DEFAULT_MAX_HOPS);

        // Corrupting a hop record breaks check_hops but never invalidates the origin envelope.
        let mut corrupted = relayed.clone();
        corrupted.hops[0].received_at = corrupted.hops[0].received_at.wrapping_add(1);
        prop_assert!(corrupted.check_hops().is_err());
        prop_assert!(corrupted.verify_envelope().is_ok());
        let Ok(corrupted_id) = corrupted.message_id() else {
            return Err(TestCaseError::fail("corrupted message_id failed"));
        };
        prop_assert_eq!(corrupted_id, msg_id);
    }
}

fn text_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_.\\-]{0,23}".prop_map(String::from)
}
