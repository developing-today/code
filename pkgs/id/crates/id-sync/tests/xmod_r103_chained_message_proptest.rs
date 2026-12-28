//! Property-based tests for `id_sync::chained_message` (#4406, #2036, #3796).
//!
//! Covers `ChainedEnvelope` sign/verify round-trips, `message_id` invariance
//! across relay hops, structural rejection bounds, hop-chain loop and cap
//! enforcement (`relay_refusal`, `check_hop_chain`, `append_hop`), and
//! `DedupeSet` FIFO eviction and zero-capacity behavior.

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet, MAX_INLINE_CONTENT_BYTES,
    RelayRefusal, RelayedMessage, chain_contains_relay, relay_refusal,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn chained_envelope_verify_and_message_id_invariant_across_hops(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,24}",
        class in "[a-z0-9._-]{1,24}",
        sequence in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        at in any::<u64>(),
        received_at in any::<u64>(),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);

        let Ok(env) = ChainedEnvelope::signed(
            &origin_key,
            &group,
            sequence,
            Vec::new(),
            &class,
            ChainedContent::Inline { bytes: payload },
            at,
        ) else {
            prop_assert!(false, "valid ChainedEnvelope::signed must succeed");
            return Ok(());
        };
        prop_assert!(env.verify().is_ok());
        let Ok(id_before) = env.message_id() else {
            prop_assert!(false, "message_id must succeed");
            return Ok(());
        };
        prop_assert_eq!(id_before.len(), 64);

        let mut relayed = RelayedMessage::new(env);
        prop_assert!(relayed.check_hops().is_ok());

        let Ok(hop) = relayed.append_hop(&relay_key, received_at) else {
            prop_assert!(false, "first valid hop must append cleanly");
            return Ok(());
        };
        prop_assert!(relayed.check_hops().is_ok());
        prop_assert!(chain_contains_relay(&relayed.hops, &hop.relay));
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &hop.relay, DEFAULT_MAX_HOPS),
            Some(RelayRefusal::AlreadyInChain)
        );

        // Message ID and origin envelope validity must not depend on hops.
        let Ok(id_after) = relayed.message_id() else {
            prop_assert!(false, "relayed message_id must succeed");
            return Ok(());
        };
        prop_assert_eq!(id_after, id_before);
        prop_assert!(relayed.verify_envelope().is_ok());

        // Appending the same relay again must be refused (loop prevention).
        prop_assert!(relayed.append_hop(&relay_key, received_at.saturating_add(1)).is_err());

        // Corrupting the hop signature breaks check_hops() but never verify_envelope().
        if let Some(first_hop) = relayed.hops.first_mut() {
            first_hop.signature = "00".repeat(64);
        }
        prop_assert!(relayed.check_hops().is_err());
        prop_assert!(relayed.verify_envelope().is_ok());
    }

    #[test]
    fn chained_envelope_rejects_empty_text_oversize_inline_and_dup_predecessors(
        origin_seed in any::<[u8; 32]>(),
        pred_byte in any::<u8>(),
        extra_bytes in 1usize..=64,
    ) {
        let key = SigningKey::from_bytes(&origin_seed);
        let pred_hex = format!("{pred_byte:02x}").repeat(32);

        // Empty group or class rejected.
        prop_assert!(
            ChainedEnvelope::signed(
                &key,
                "",
                0,
                Vec::new(),
                "durable",
                ChainedContent::Inline { bytes: Vec::new() },
                0,
            )
            .is_err(),
            "expected rejection for empty group"
        );
        prop_assert!(
            ChainedEnvelope::signed(
                &key,
                "grp",
                0,
                Vec::new(),
                "",
                ChainedContent::Inline { bytes: Vec::new() },
                0,
            )
            .is_err(),
            "expected rejection for empty class"
        );

        // Duplicate predecessor rejected.
        prop_assert!(
            ChainedEnvelope::signed(
                &key,
                "grp",
                1,
                vec![pred_hex.clone(), pred_hex],
                "durable",
                ChainedContent::Inline { bytes: Vec::new() },
                0,
            )
            .is_err(),
            "expected rejection for duplicate predecessor"
        );

        // Oversized inline content rejected.
        let oversized = vec![0u8; MAX_INLINE_CONTENT_BYTES.saturating_add(extra_bytes)];
        prop_assert!(
            ChainedEnvelope::signed(
                &key,
                "grp",
                2,
                Vec::new(),
                "durable",
                ChainedContent::Inline { bytes: oversized },
                0,
            )
            .is_err(),
            "expected rejection for oversized inline content"
        );
    }

    #[test]
    fn dedupe_set_enforces_fifo_eviction_and_zero_capacity_mode(
        origin_seed in any::<[u8; 32]>(),
        cap in 1usize..=5,
        extra in 1usize..=4,
    ) {
        let key = SigningKey::from_bytes(&origin_seed);
        let total = cap.saturating_add(extra);
        let mut envs = Vec::with_capacity(total);
        for seq in 0..total {
            let Ok(env) = ChainedEnvelope::signed(
                &key,
                "grp",
                seq as u64,
                Vec::new(),
                "durable",
                ChainedContent::Inline {
                    bytes: vec![seq as u8],
                },
                1000,
            ) else {
                prop_assert!(false, "envelope construction must succeed");
                return Ok(());
            };
            envs.push(env);
        }

        let mut dedupe = DedupeSet::with_capacity(cap);
        prop_assert_eq!(dedupe.capacity(), cap);
        prop_assert!(dedupe.is_empty());

        for env in &envs {
            let Ok(first) = dedupe.observe(env) else {
                prop_assert!(false, "observe must succeed");
                return Ok(());
            };
            prop_assert!(first);
            let evicted_before = dedupe.evicted();
            let Ok(dup) = dedupe.observe(env) else {
                prop_assert!(false, "duplicate observe must succeed");
                return Ok(());
            };
            prop_assert!(!dup);
            prop_assert_eq!(dedupe.evicted(), evicted_before);
            prop_assert!(dedupe.len() <= cap);
        }

        prop_assert_eq!(dedupe.len(), cap);
        prop_assert_eq!(dedupe.evicted(), extra as u64);

        // Oldest `extra` IDs were evicted; newest `cap` IDs remain retained.
        for (idx, env) in envs.iter().enumerate() {
            let Ok(id) = env.message_id() else {
                prop_assert!(false, "message_id must succeed");
                return Ok(());
            };
            prop_assert_eq!(dedupe.contains(&id), idx >= extra);
        }

        // Zero-capacity set retains nothing and never suppresses.
        let mut zero = DedupeSet::with_capacity(0);
        if let Some(first_env) = envs.first() {
            prop_assert_eq!(zero.observe(first_env).ok(), Some(true));
            prop_assert_eq!(zero.observe(first_env).ok(), Some(true));
            prop_assert!(zero.is_empty());
            prop_assert_eq!(zero.evicted(), 0);
        }
    }
}
