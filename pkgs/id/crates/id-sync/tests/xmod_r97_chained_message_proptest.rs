//! Property-based tests for `id_sync::chained_message`.
//!
//! Covers `ChainedEnvelope` signing, JSON round-trip and message-ID stability,
//! `RelayedMessage` hop-chain independence from envelope validity, loop and cap
//! refusal invariants, `DedupeSet` bounded FIFO eviction and zero-capacity mode,
//! and structural bound enforcement.
//!
//! Refs #2036, #3796, #4406.

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet, HopRecord,
    MAX_INLINE_CONTENT_BYTES, RelayRefusal, RelayedMessage, chain_contains_relay,
    check_hop_chain, relay_refusal,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Signed `ChainedEnvelope` instances validate, verify, produce a 64-char
    /// lower-case hex message ID, and survive JSON round-trip identically.
    #[test]
    fn prop_signed_envelope_verifies_and_roundtrips_json(
        seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,24}",
        class in "[a-z0-9._-]{1,24}",
        seq in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..128),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let Ok(env) = ChainedEnvelope::signed(
            &key,
            &group,
            seq,
            Vec::new(),
            &class,
            ChainedContent::Inline { bytes: payload },
            at,
        ) else {
            prop_assert!(false, "ChainedEnvelope::signed failed on valid inputs");
            return Ok(());
        };

        prop_assert!(env.validate().is_ok());
        prop_assert!(env.verify().is_ok());

        let Ok(id1) = env.message_id() else {
            prop_assert!(false, "message_id failed");
            return Ok(());
        };
        prop_assert_eq!(id1.len(), 64);

        let Ok(encoded) = serde_json::to_vec(&env) else {
            prop_assert!(false, "serde_json::to_vec failed");
            return Ok(());
        };
        let Ok(decoded) = serde_json::from_slice::<ChainedEnvelope>(&encoded) else {
            prop_assert!(false, "serde_json::from_slice failed");
            return Ok(());
        };
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());
        let Ok(id2) = decoded.message_id() else {
            prop_assert!(false, "decoded message_id failed");
            return Ok(());
        };
        prop_assert_eq!(id1, id2);
    }

    /// Appending valid hops preserves `message_id()`, passes `check_hops()`,
    /// and tampering a hop breaks `check_hops()` without affecting `verify_envelope()`.
    #[test]
    fn prop_relay_hops_preserve_message_id_and_envelope_independence(
        origin_seed in any::<[u8; 32]>(),
        hop_count in 1usize..=DEFAULT_MAX_HOPS,
        at in 1_000u64..=100_000,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let Ok(env) = ChainedEnvelope::signed(
            &origin_key,
            "grp-main",
            1,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: vec![1, 2, 3] },
            at,
        ) else {
            prop_assert!(false, "envelope sign failed");
            return Ok(());
        };
        let Ok(orig_id) = env.message_id() else {
            prop_assert!(false, "orig message_id failed");
            return Ok(());
        };

        let mut relayed = RelayedMessage::new(env);
        for i in 0..hop_count {
            let mut relay_seed = [0u8; 32];
            relay_seed[0] = (i as u8).wrapping_add(1);
            relay_seed[1] = 0xA5;
            let relay_key = SigningKey::from_bytes(&relay_seed);
            let hop_res = relayed.append_hop(&relay_key, at.saturating_add(i as u64 + 1));
            prop_assert!(hop_res.is_ok());
        }

        let Ok(relayed_id) = relayed.message_id() else {
            prop_assert!(false, "relayed message_id failed");
            return Ok(());
        };
        prop_assert_eq!(relayed_id, orig_id);
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());

        // Tampering a hop record invalidates the hop chain, but NEVER the origin envelope.
        if let Some(first_hop) = relayed.hops.first_mut() {
            first_hop.received_at = first_hop.received_at.wrapping_add(999);
        }
        prop_assert!(relayed.check_hops().is_err());
        prop_assert!(relayed.verify_envelope().is_ok());
    }

    /// Loop detection (`AlreadyInChain`), cap enforcement (`CapReached`), and
    /// `check_hop_chain` cap boundaries hold across arbitrary hop counts.
    #[test]
    fn prop_hop_chain_loop_and_cap_refusals(
        origin_seed in any::<[u8; 32]>(),
        at in 100u64..=50_000,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let Ok(env) = ChainedEnvelope::signed(
            &origin_key,
            "grp-cap",
            7,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: vec![42] },
            at,
        ) else {
            prop_assert!(false, "envelope sign failed");
            return Ok(());
        };
        let Ok(msg_id) = env.message_id() else {
            prop_assert!(false, "message_id failed");
            return Ok(());
        };

        let mut relayed = RelayedMessage::new(env);
        let mut relay_keys = Vec::with_capacity(DEFAULT_MAX_HOPS + 1);
        for i in 0..=DEFAULT_MAX_HOPS {
            let mut seed = [0u8; 32];
            seed[0] = (i as u8).wrapping_add(10);
            seed[31] = 0x5A;
            relay_keys.push(SigningKey::from_bytes(&seed));
        }

        for (i, key) in relay_keys.iter().take(DEFAULT_MAX_HOPS).enumerate() {
            prop_assert!(relayed.append_hop(key, at + i as u64).is_ok());
            let relay_id = relayed.hops[i].relay.clone();
            prop_assert!(chain_contains_relay(&relayed.hops, &relay_id));
            prop_assert_eq!(
                relay_refusal(&relayed.hops, &relay_id, DEFAULT_MAX_HOPS),
                Some(RelayRefusal::AlreadyInChain)
            );
            // Re-appending a relay already in the chain must fail.
            prop_assert!(relayed.append_hop(key, at + 100).is_err());
        }

        // At DEFAULT_MAX_HOPS, an unseen relay is refused with CapReached.
        let fresh_key = &relay_keys[DEFAULT_MAX_HOPS];
        prop_assert!(relayed.append_hop(fresh_key, at + 200).is_err());
        prop_assert_eq!(
            relay_refusal(&relayed.hops, "unseen-relay-id", DEFAULT_MAX_HOPS),
            Some(RelayRefusal::CapReached)
        );
        prop_assert!(check_hop_chain(&msg_id, &relayed.hops, DEFAULT_MAX_HOPS).is_ok());
        prop_assert!(check_hop_chain(&msg_id, &relayed.hops, DEFAULT_MAX_HOPS - 1).is_err());
    }

    /// `DedupeSet` suppresses duplicates within capacity, evicts FIFO once full,
    /// and disables retention cleanly when `capacity == 0`.
    #[test]
    fn prop_dedupe_set_capacity_fifo_eviction_and_zero_cap(
        seed in any::<[u8; 32]>(),
        cap in 0usize..=5,
        count in 1usize..=10,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut envelopes = Vec::with_capacity(count);
        for i in 0..count {
            let Ok(env) = ChainedEnvelope::signed(
                &key,
                "grp-dedupe",
                i as u64,
                Vec::new(),
                "durable",
                ChainedContent::Inline { bytes: vec![i as u8] },
                1_000 + i as u64,
            ) else {
                prop_assert!(false, "envelope sign failed");
                return Ok(());
            };
            envelopes.push(env);
        }

        let mut dedupe = DedupeSet::with_capacity(cap);
        prop_assert_eq!(dedupe.capacity(), cap);
        prop_assert!(dedupe.is_empty());

        for env in &envelopes {
            let Ok(first) = dedupe.observe(env) else {
                prop_assert!(false, "observe failed");
                return Ok(());
            };
            prop_assert!(first);

            let Ok(second) = dedupe.observe(env) else {
                prop_assert!(false, "duplicate observe failed");
                return Ok(());
            };
            if cap == 0 {
                prop_assert!(second);
                prop_assert_eq!(dedupe.len(), 0);
            } else {
                prop_assert!(!second);
                prop_assert!(dedupe.len() <= cap);
            }
        }

        if cap == 0 {
            prop_assert_eq!(dedupe.evicted(), 0);
            prop_assert!(dedupe.is_empty());
        } else {
            prop_assert_eq!(dedupe.len(), count.min(cap));
            prop_assert_eq!(dedupe.evicted(), count.saturating_sub(cap) as u64);
            let retained_start = count.saturating_sub(cap);
            for (i, env) in envelopes.iter().enumerate() {
                let Ok(id) = env.message_id() else {
                    prop_assert!(false, "message_id failed");
                    return Ok(());
                };
                prop_assert_eq!(dedupe.contains(&id), i >= retained_start);
            }
        }
    }

    /// Structural bounds reject empty group/class, oversized inline payloads,
    /// duplicate predecessors, and self-referencing hop records.
    #[test]
    fn prop_structural_bounds_enforced_on_inline_and_predecessors(
        seed in any::<[u8; 32]>(),
        extra_bytes in 1usize..=32,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let pred = "a".repeat(64);

        // Empty group or empty class rejected.
        prop_assert!(
            ChainedEnvelope::signed(
                &key,
                "",
                1,
                Vec::new(),
                "durable",
                ChainedContent::Inline { bytes: Vec::new() },
                1,
            )
            .is_err(),
            "invalid chained envelope must be rejected"
        );
        prop_assert!(
            ChainedEnvelope::signed(
                &key,
                "grp",
                1,
                Vec::new(),
                "",
                ChainedContent::Inline { bytes: Vec::new() },
                1,
            )
            .is_err(),
            "invalid chained envelope must be rejected"
        );

        // Duplicate predecessor rejected.
        prop_assert!(
            ChainedEnvelope::signed(
                &key,
                "grp",
                1,
                vec![pred.clone(), pred],
                "durable",
                ChainedContent::Inline { bytes: Vec::new() },
                1,
            )
            .is_err(),
            "invalid chained envelope must be rejected"
        );

        // Oversized inline content rejected.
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
            .is_err(),
            "invalid chained envelope must be rejected"
        );

        // Malformed message_id rejected by HopRecord::signed.
        prop_assert!(HopRecord::signed(&key, "not-a-hex-id", None, 1).is_err());
    }
}
