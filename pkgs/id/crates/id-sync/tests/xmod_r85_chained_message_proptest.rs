//! Property-based tests for `id_sync::chained_message`:
//! origin-signed `ChainedEnvelope` round-trip and structural bounds,
//! hop-independence of `message_id` and `verify_envelope`, hop-chain
//! loop/cap enforcement (`append_hop`, `check_hop_chain`, `relay_refusal`),
//! and bounded FIFO `DedupeSet` eviction invariants.
//!
//! Refs #4406

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    CHAINED_MESSAGE_KIND, ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet, HopRecord,
    MAX_INLINE_CONTENT_BYTES, MAX_PREDECESSORS, MAX_TEXT_BYTES, RelayRefusal, RelayedMessage,
    chain_contains_relay, check_hop_chain, relay_refusal,
};
use proptest::prelude::*;

trait TestResultExt<T> {
    fn test_result(self, context: &str) -> Result<T, TestCaseError>;
}

impl<T, E: std::fmt::Display> TestResultExt<T> for Result<T, E> {
    fn test_result(self, context: &str) -> Result<T, TestCaseError> {
        self.map_err(|error| TestCaseError::fail(format!("{context}: {error}")))
    }
}

fn arb_content() -> impl Strategy<Value = ChainedContent> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..256)
            .prop_map(|bytes| ChainedContent::Inline { bytes }),
        ("[0-9a-f]{64}", any::<u64>()).prop_map(|(hash, size)| ChainedContent::Blob { hash, size }),
    ]
}

proptest! {
    #[test]
    fn signed_envelope_roundtrips_json_and_message_id_is_hop_independent(
        origin_seed in any::<[u8; 32]>(),
        hop_seed in any::<[u8; 32]>(),
        group in "[a-z0-9._-]{1,32}",
        class in "[a-z0-9._-]{1,32}",
        sequence in any::<u64>(),
        at in any::<u64>(),
        received_at in any::<u64>(),
        content in arb_content(),
    ) {
        prop_assert_eq!(CHAINED_MESSAGE_KIND, "chained.message");
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let hop_key = SigningKey::from_bytes(&hop_seed);

        let env = ChainedEnvelope::signed(&origin_key, &group, sequence, Vec::new(), &class, content, at)
            .test_result("valid envelope must sign")?;
        env.verify().test_result("freshly signed envelope must verify")?;

        let wire = serde_json::to_vec(&env).test_result("envelope serializes")?;
        let decoded: ChainedEnvelope = serde_json::from_slice(&wire).test_result("envelope deserializes")?;
        prop_assert_eq!(&decoded, &env);
        prop_assert_eq!(decoded.message_id().test_result("id")?, env.message_id().test_result("id")?);

        let direct = RelayedMessage::new(env.clone());
        let direct_id = direct.message_id().test_result("direct id")?;

        let mut relayed = RelayedMessage::new(env);
        relayed.append_hop(&hop_key, received_at).test_result("first hop appends")?;
        prop_assert_eq!(relayed.message_id().test_result("relayed id")?, direct_id);
        relayed.verify_envelope().test_result("envelope stays valid after hop")?;
        relayed.check_hops().test_result("single valid hop passes check_hops")?;

        // Corrupting hop signature breaks check_hops but never verify_envelope
        relayed.hops[0].signature = "00".repeat(64);
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_err());
    }

    #[test]
    fn envelope_rejects_structural_bound_violations(
        origin_seed in any::<[u8; 32]>(),
        extra_bytes in 1usize..64usize,
        bad_hash in "[g-z]{1,64}",
    ) {
        let key = SigningKey::from_bytes(&origin_seed);
        let ok_content = ChainedContent::Inline { bytes: b"ok".to_vec() };

        // Empty group or class
        prop_assert!(ChainedEnvelope::signed(&key, "", 0, Vec::new(), "durable", ok_content.clone(), 1).is_err());
        prop_assert!(ChainedEnvelope::signed(&key, "g", 0, Vec::new(), "", ok_content.clone(), 1).is_err());

        // Over MAX_TEXT_BYTES
        let long_text = "a".repeat(MAX_TEXT_BYTES + 1);
        prop_assert!(ChainedEnvelope::signed(&key, &long_text, 0, Vec::new(), "durable", ok_content.clone(), 1).is_err());
        prop_assert!(ChainedEnvelope::signed(&key, "g", 0, Vec::new(), &long_text, ok_content.clone(), 1).is_err());

        // Over MAX_INLINE_CONTENT_BYTES
        let big_inline = ChainedContent::Inline {
            bytes: vec![0u8; MAX_INLINE_CONTENT_BYTES + extra_bytes],
        };
        prop_assert!(ChainedEnvelope::signed(&key, "g", 0, Vec::new(), "durable", big_inline, 1).is_err());

        // Malformed blob hash
        let bad_blob = ChainedContent::Blob { hash: bad_hash, size: 10 };
        prop_assert!(ChainedEnvelope::signed(&key, "g", 0, Vec::new(), "durable", bad_blob, 1).is_err());

        // Duplicate predecessor
        let pred = "ab".repeat(32);
        prop_assert!(ChainedEnvelope::signed(&key, "g", 0, vec![pred.clone(), pred], "durable", ok_content.clone(), 1).is_err());

        // Too many predecessors
        let too_many: Vec<String> = (0..=MAX_PREDECESSORS)
            .map(|i| format!("{:064x}", i))
            .collect();
        prop_assert!(ChainedEnvelope::signed(&key, "g", 0, too_many, "durable", ok_content, 1).is_err());
    }

    #[test]
    fn hop_chain_enforces_loop_detection_and_default_cap(
        base_seed in 1u8..200u8,
        ts in 1_000u64..100_000u64,
    ) {
        let origin_key = SigningKey::from_bytes(&[base_seed; 32]);
        let env = ChainedEnvelope::signed(
            &origin_key,
            "grp",
            1,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: b"hi".to_vec() },
            ts,
        )
        .test_result("envelope signs")?;
        let msg_id = env.message_id().test_result("msg id")?;
        let mut relayed = RelayedMessage::new(env);

        // Append DEFAULT_MAX_HOPS distinct relays
        for offset in 1..=(DEFAULT_MAX_HOPS as u8) {
            let k = SigningKey::from_bytes(&[base_seed.wrapping_add(offset); 32]);
            let hop = relayed.append_hop(&k, ts.saturating_add(u64::from(offset))).test_result("hop appends")?;
            prop_assert!(chain_contains_relay(&relayed.hops, &hop.relay));
            // Self-hop is always refused
            prop_assert!(HopRecord::signed(&k, &msg_id, Some(&hop.relay), ts).is_err());
        }

        prop_assert_eq!(relayed.hops.len(), DEFAULT_MAX_HOPS);
        relayed.check_hops().test_result("chain at cap is valid")?;
        prop_assert!(check_hop_chain(&msg_id, &relayed.hops, DEFAULT_MAX_HOPS).is_ok());

        // Repeating any existing relay yields AlreadyInChain
        let first_relay = relayed.hops[0].relay.clone();
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &first_relay, DEFAULT_MAX_HOPS),
            Some(RelayRefusal::AlreadyInChain)
        );
        let repeat_key = SigningKey::from_bytes(&[base_seed.wrapping_add(1); 32]);
        prop_assert!(relayed.append_hop(&repeat_key, ts.saturating_add(99)).is_err());

        // A new relay beyond DEFAULT_MAX_HOPS yields CapReached
        let extra_key = SigningKey::from_bytes(&[base_seed.wrapping_add(50); 32]);
        let extra_hop = HopRecord::signed(&extra_key, &msg_id, Some(&relayed.hops[DEFAULT_MAX_HOPS - 1].relay), ts.saturating_add(100))
            .test_result("extra hop signs")?;
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &extra_hop.relay, DEFAULT_MAX_HOPS),
            Some(RelayRefusal::CapReached)
        );
        prop_assert!(relayed.append_hop(&extra_key, ts.saturating_add(100)).is_err());
    }

    #[test]
    fn dedupe_set_fifo_eviction_and_zero_capacity_invariants(
        capacity in 0usize..6usize,
        count in 1usize..12usize,
    ) {
        let key = SigningKey::from_bytes(&[42u8; 32]);
        let mut dedupe = DedupeSet::with_capacity(capacity);
        prop_assert_eq!(dedupe.capacity(), capacity);
        prop_assert!(dedupe.is_empty());

        let mut envs = Vec::with_capacity(count);
        for seq in 0..count {
            let env = ChainedEnvelope::signed(
                &key,
                "dedupe-grp",
                seq as u64,
                Vec::new(),
                "durable",
                ChainedContent::Inline { bytes: vec![seq as u8] },
                1000,
            )
            .test_result("env signs")?;
            envs.push(env);
        }

        for env in &envs {
            prop_assert!(dedupe.observe(env).test_result("first observe")?);
            if capacity > 0 {
                // Immediate duplicate is suppressed without eviction
                let evicted_before = dedupe.evicted();
                prop_assert!(!dedupe.observe(env).test_result("dup observe")?);
                prop_assert_eq!(dedupe.evicted(), evicted_before);
            }
        }

        if capacity == 0 {
            prop_assert_eq!(dedupe.len(), 0);
            prop_assert_eq!(dedupe.evicted(), 0);
            prop_assert!(dedupe.is_empty());
        } else {
            let expected_len = count.min(capacity);
            let expected_evicted = count.saturating_sub(capacity) as u64;
            prop_assert_eq!(dedupe.len(), expected_len);
            prop_assert_eq!(dedupe.evicted(), expected_evicted);
            // Newest entry is always retained; oldest is evicted if count > capacity
            let newest_id = envs[count - 1].message_id().test_result("newest id")?;
            prop_assert!(dedupe.contains(&newest_id));
            if count > capacity {
                let oldest_id = envs[0].message_id().test_result("oldest id")?;
                prop_assert!(!dedupe.contains(&oldest_id));
            }
        }
    }
}
