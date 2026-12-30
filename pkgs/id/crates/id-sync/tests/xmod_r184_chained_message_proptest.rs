//! Property-based tests for `id_sync::chained_message` envelope signing,
//! verification, structural bounds, hop-chain loop/cap checks, message-ID
//! hop invariance, and `DedupeSet` bounded FIFO eviction.
//!
//! Producer batch: `gemini-id-sync-audit-r184` (`Refs #2036, #3796`).

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DedupeSet, MAX_INLINE_CONTENT_BYTES, MAX_PREDECESSORS,
    MAX_TEXT_BYTES, RelayRefusal, RelayedMessage, chain_contains_relay, check_hop_chain,
    relay_refusal,
};
use proptest::prelude::*;

fn to_hex_64(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn arb_content() -> impl Strategy<Value = ChainedContent> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..=256)
            .prop_map(|bytes| ChainedContent::Inline { bytes }),
        (any::<[u8; 32]>(), any::<u64>()).prop_map(|(hash_bytes, size)| ChainedContent::Blob {
            hash: to_hex_64(&hash_bytes),
            size,
        }),
    ]
}

fn arb_unique_predecessors() -> impl Strategy<Value = Vec<String>> {
    prop::collection::btree_set(any::<[u8; 32]>(), 0..=4)
        .prop_map(|set| set.iter().map(to_hex_64).collect())
}

proptest! {
    #[test]
    fn chained_envelope_sign_verify_json_roundtrip_and_stable_id(
        secret in any::<[u8; 32]>(),
        group in "[a-zA-Z0-9._-]{1,32}",
        sequence in any::<u64>(),
        predecessors in arb_unique_predecessors(),
        class in "[a-zA-Z0-9._-]{1,24}",
        content in arb_content(),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&secret);
        let Ok(env) = ChainedEnvelope::signed(&key, &group, sequence, predecessors, &class, content, at)
        else {
            return Err(TestCaseError::fail("valid chained envelope failed to sign"));
        };

        prop_assert!(env.validate().is_ok());
        prop_assert!(env.verify().is_ok());

        let Ok(id1) = env.message_id() else {
            return Err(TestCaseError::fail("message_id failed"));
        };
        let Ok(id2) = env.message_id() else {
            return Err(TestCaseError::fail("second message_id failed"));
        };
        prop_assert_eq!(&id1, &id2);
        prop_assert_eq!(id1.len(), 64);

        let Ok(json) = serde_json::to_string(&env) else {
            return Err(TestCaseError::fail("serde_json serialization failed"));
        };
        let Ok(decoded) = serde_json::from_str::<ChainedEnvelope>(&json) else {
            return Err(TestCaseError::fail("serde_json deserialization failed"));
        };
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());
        let Ok(decoded_id) = decoded.message_id() else {
            return Err(TestCaseError::fail("decoded message_id failed"));
        };
        prop_assert_eq!(decoded_id, id1);
    }

    #[test]
    fn chained_envelope_tampering_and_bounds_rejected(
        secret in any::<[u8; 32]>(),
        group in "[a-zA-Z0-9_-]{1,16}",
        sequence in any::<u64>(),
        class in "[a-zA-Z0-9_-]{1,16}",
        at in any::<u64>(),
        pred in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&secret);
        let Ok(env) = ChainedEnvelope::signed(
            &key,
            &group,
            sequence,
            vec![],
            &class,
            ChainedContent::Inline { bytes: vec![1, 2, 3] },
            at,
        ) else {
            return Err(TestCaseError::fail("baseline envelope failed to sign"));
        };

        // Mutating sequence breaks verification
        let mut bad_seq = env.clone();
        bad_seq.sequence = bad_seq.sequence.wrapping_add(1);
        prop_assert!(bad_seq.verify().is_err());

        // Mutating group breaks verification
        let mut bad_group = env;
        bad_group.group.push('x');
        prop_assert!(bad_group.verify().is_err());

        // Empty group or class rejected
        let sign_attempt_0 = ChainedEnvelope::signed(
            &key,
            "",
            sequence,
            vec![],
            &class,
            ChainedContent::Inline { bytes: Vec::new() },
            at,
        );
        prop_assert!(sign_attempt_0.is_err());;
        let sign_attempt_1 = ChainedEnvelope::signed(
            &key,
            &group,
            sequence,
            vec![],
            "",
            ChainedContent::Inline { bytes: Vec::new() },
            at,
        );
        prop_assert!(sign_attempt_1.is_err());;

        // Over-length text rejected
        let long_group = "g".repeat(MAX_TEXT_BYTES + 1);
        let sign_attempt_2 = ChainedEnvelope::signed(
            &key,
            &long_group,
            sequence,
            vec![],
            &class,
            ChainedContent::Inline { bytes: Vec::new() },
            at,
        );
        prop_assert!(sign_attempt_2.is_err());;

        // Over-length inline content rejected
        let oversized = vec![0u8; MAX_INLINE_CONTENT_BYTES + 1];
        let sign_attempt_3 = ChainedEnvelope::signed(
            &key,
            &group,
            sequence,
            vec![],
            &class,
            ChainedContent::Inline { bytes: oversized },
            at,
        );
        prop_assert!(sign_attempt_3.is_err());;

        // Duplicate predecessor rejected
        let p_hex = to_hex_64(&pred);
        let sign_attempt_4 = ChainedEnvelope::signed(
            &key,
            &group,
            sequence,
            vec![p_hex.clone(), p_hex],
            &class,
            ChainedContent::Inline { bytes: Vec::new() },
            at,
        );
        prop_assert!(sign_attempt_4.is_err());;

        // Too many predecessors rejected
        let too_many: Vec<String> = (0..=(MAX_PREDECESSORS))
            .map(|i| {
                let mut b = [0u8; 32];
                b[..8].copy_from_slice(&(i as u64).to_be_bytes());
                to_hex_64(&b)
            })
            .collect();
        let sign_attempt_5 = ChainedEnvelope::signed(
            &key,
            &group,
            sequence,
            too_many,
            &class,
            ChainedContent::Inline { bytes: Vec::new() },
            at,
        );
        prop_assert!(sign_attempt_5.is_err());;
    }

    #[test]
    fn relayed_message_hops_preserve_message_id_and_detect_loops_and_caps(
        origin_secret in any::<[u8; 32]>(),
        r1_secret in any::<[u8; 32]>(),
        r2_secret in any::<[u8; 32]>(),
        r3_secret in any::<[u8; 32]>(),
        t1 in any::<u64>(),
        t2 in any::<u64>(),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_secret);
        let r1 = SigningKey::from_bytes(&r1_secret);
        let r2 = SigningKey::from_bytes(&r2_secret);
        let r3 = SigningKey::from_bytes(&r3_secret);

        let r1_id = to_hex_64(&r1.verifying_key().to_bytes());
        let r2_id = to_hex_64(&r2.verifying_key().to_bytes());
        let r3_id = to_hex_64(&r3.verifying_key().to_bytes());
        prop_assume!(r1_id != r2_id && r2_id != r3_id && r1_id != r3_id);

        let Ok(env) = ChainedEnvelope::signed(
            &origin_key,
            "grp-1",
            1,
            vec![],
            "durable",
            ChainedContent::Inline { bytes: b"hello".to_vec() },
            t1,
        ) else {
            return Err(TestCaseError::fail("envelope sign failed"));
        };
        let Ok(base_id) = env.message_id() else {
            return Err(TestCaseError::fail("base message_id failed"));
        };

        let mut relayed = RelayedMessage::new(env);
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());

        prop_assert!(relayed.append_hop(&r1, t1).is_ok());
        prop_assert!(relayed.append_hop(&r2, t2).is_ok());
        prop_assert!(relayed.check_hops().is_ok());

        let Ok(relayed_id) = relayed.message_id() else {
            return Err(TestCaseError::fail("relayed message_id failed"));
        };
        prop_assert_eq!(&relayed_id, &base_id);

        prop_assert!(chain_contains_relay(&relayed.hops, &r1_id));
        prop_assert!(!chain_contains_relay(&relayed.hops, &r3_id));
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &r1_id, 4),
            Some(RelayRefusal::AlreadyInChain)
        );
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &r3_id, 2),
            Some(RelayRefusal::CapReached)
        );
        prop_assert_eq!(relay_refusal(&relayed.hops, &r3_id, 3), None);
        prop_assert!(check_hop_chain(&base_id, &relayed.hops, 2).is_ok());
        prop_assert!(check_hop_chain(&base_id, &relayed.hops, 1).is_err());

        // Loop attempt rejected
        prop_assert!(relayed.append_hop(&r1, t2).is_err());
    }

    #[test]
    fn dedupe_set_bounded_fifo_eviction_and_zero_capacity(
        secret in any::<[u8; 32]>(),
        capacity in 0usize..=6usize,
        count in 1usize..=12usize,
    ) {
        let key = SigningKey::from_bytes(&secret);
        let mut dedupe = DedupeSet::with_capacity(capacity);
        prop_assert_eq!(dedupe.capacity(), capacity);
        prop_assert!(dedupe.is_empty());

        let mut envelopes = Vec::with_capacity(count);
        for seq in 0..count {
            let Ok(env) = ChainedEnvelope::signed(
                &key,
                "grp-dedupe",
                seq as u64,
                vec![],
                "durable",
                ChainedContent::Inline { bytes: Vec::new() },
                1000,
            ) else {
                return Err(TestCaseError::fail("dedupe envelope sign failed"));
            };
            envelopes.push(env);
        }

        for env in &envelopes {
            let Ok(first) = dedupe.observe(env) else {
                return Err(TestCaseError::fail("observe failed"));
            };
            prop_assert!(first);

            let Ok(second) = dedupe.observe(env) else {
                return Err(TestCaseError::fail("second observe failed"));
            };
            if capacity == 0 {
                prop_assert!(second);
                prop_assert_eq!(dedupe.len(), 0);
            } else {
                prop_assert!(!second);
                prop_assert!(dedupe.len() <= capacity);
            }
        }

        if capacity == 0 {
            prop_assert_eq!(dedupe.evicted(), 0);
            prop_assert!(dedupe.is_empty());
        } else {
            prop_assert_eq!(dedupe.len(), count.min(capacity));
            prop_assert_eq!(dedupe.evicted(), count.saturating_sub(capacity) as u64);
            let Ok(last_id) = envelopes[count - 1].message_id() else {
                return Err(TestCaseError::fail("last message_id failed"));
            };
            prop_assert!(dedupe.contains(&last_id));
        }
    }
}
