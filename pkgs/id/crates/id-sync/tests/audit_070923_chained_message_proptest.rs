#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::missing_panics_doc,
    clippy::missing_errors_doc,
    missing_docs
)]

//! Property-based tests for `id_sync::chained_message` (#3796, #2036).
//!
//! Covers hop-independent message IDs, envelope tamper detection, hop-chain
//! loop/self-hop/cap refusal invariants, `DedupeSet` FIFO eviction and zero
//! capacity behavior, and inline content size bounds.

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DedupeSet, HopRecord, MAX_INLINE_CONTENT_BYTES,
    RelayRefusal, RelayedMessage, chain_contains_relay, check_hop_chain, relay_refusal,
};
use proptest::prelude::*;

fn signing_key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_key_id(seed: u8) -> String {
    let bytes = signing_key_from_seed(seed).verifying_key().to_bytes();
    let mut out = String::with_capacity(64);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn envelope_message_id_is_hop_independent_and_tamper_evident(
        origin_seed in 1_u8..=40_u8,
        hop_count in 1_usize..=4_usize,
        group in "[a-z0-9_-]{1,16}",
        class in "[a-z0-9_.-]{1,16}",
        sequence in any::<u64>(),
        at in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let origin = signing_key_from_seed(origin_seed);
        let env = ChainedEnvelope::signed(
            &origin,
            &group,
            sequence,
            Vec::new(),
            &class,
            ChainedContent::Inline { bytes: payload },
            at,
        )
        .unwrap();
        prop_assert!(env.verify().is_ok());

        let direct_id = env.message_id().unwrap();
        let mut relayed = RelayedMessage::new(env.clone());
        for idx in 0..hop_count {
            let hop_seed = origin_seed
                .wrapping_add(10)
                .wrapping_add(u8::try_from(idx).unwrap());
            let hop_key = signing_key_from_seed(hop_seed);
            let received_at = at.saturating_add(u64::try_from(idx + 1).unwrap());
            relayed.append_hop(&hop_key, received_at).unwrap();
        }

        prop_assert_eq!(relayed.message_id().unwrap(), direct_id);
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());

        let mut corrupted_hops = relayed;
        corrupted_hops.hops[0].signature = "00".repeat(64);
        prop_assert!(corrupted_hops.verify_envelope().is_ok());
        prop_assert!(corrupted_hops.check_hops().is_err());

        let mut tampered_env = env;
        tampered_env.sequence = tampered_env.sequence.wrapping_add(1);
        prop_assert!(tampered_env.verify().is_err());
    }

    #[test]
    fn hop_chain_loop_self_hop_and_cap_refusals(
        origin_seed in 1_u8..=40_u8,
        hop_count in 1_usize..=4_usize,
        base_ts in 1_000_u64..=100_000_u64,
    ) {
        let origin = signing_key_from_seed(origin_seed);
        let env = ChainedEnvelope::signed(
            &origin,
            "grp",
            0,
            Vec::new(),
            "note",
            ChainedContent::Inline {
                bytes: b"hello".to_vec(),
            },
            base_ts,
        )
        .unwrap();

        let mut relayed = RelayedMessage::new(env);
        let mut seeds = Vec::with_capacity(hop_count);
        for idx in 0..hop_count {
            let seed = origin_seed
                .wrapping_add(50)
                .wrapping_add(u8::try_from(idx).unwrap());
            seeds.push(seed);
            let key = signing_key_from_seed(seed);
            relayed
                .append_hop(&key, base_ts.saturating_add(u64::try_from(idx + 1).unwrap()))
                .unwrap();
        }

        let msg_id = relayed.message_id().unwrap();
        prop_assert!(check_hop_chain(&msg_id, &relayed.hops, hop_count).is_ok());
        prop_assert!(check_hop_chain(&msg_id, &relayed.hops, hop_count - 1).is_err());

        for &seed in &seeds {
            let relay_id = hex_key_id(seed);
            prop_assert!(chain_contains_relay(&relayed.hops, &relay_id));
            prop_assert_eq!(
                relay_refusal(&relayed.hops, &relay_id, hop_count + 4),
                Some(RelayRefusal::AlreadyInChain)
            );
        }

        let fresh_relay_id = hex_key_id(origin_seed.wrapping_add(120));
        prop_assert!(!chain_contains_relay(&relayed.hops, &fresh_relay_id));
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &fresh_relay_id, hop_count),
            Some(RelayRefusal::CapReached)
        );
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &fresh_relay_id, hop_count + 1),
            None
        );

        let self_seed = seeds[0];
        let self_id = hex_key_id(self_seed);
        let self_hop = HopRecord::signed(
            &signing_key_from_seed(self_seed),
            &msg_id,
            Some(&self_id),
            base_ts,
        );
        prop_assert!(self_hop.is_err());
    }

    #[test]
    fn dedupe_set_capacity_eviction_and_zero_cap_invariants(
        cap in 0_usize..=8_usize,
        count in 1_usize..=14_usize,
        seed in 1_u8..=80_u8,
    ) {
        let origin = signing_key_from_seed(seed);
        let mut dedupe = DedupeSet::with_capacity(cap);
        prop_assert_eq!(dedupe.capacity(), cap);
        prop_assert!(dedupe.is_empty());

        let mut ids = Vec::with_capacity(count);
        for seq in 0..count {
            let env = ChainedEnvelope::signed(
                &origin,
                "dedupe-group",
                u64::try_from(seq).unwrap(),
                Vec::new(),
                "event",
                ChainedContent::Inline {
                    bytes: vec![u8::try_from(seq).unwrap()],
                },
                1_000,
            )
            .unwrap();
            let id = env.message_id().unwrap();
            ids.push(id.clone());

            prop_assert!(dedupe.observe(&env).unwrap());
            if cap == 0 {
                prop_assert_eq!(dedupe.len(), 0);
                prop_assert!(dedupe.is_empty());
                prop_assert_eq!(dedupe.evicted(), 0);
                prop_assert!(!dedupe.contains(&id));
            } else {
                let len_before = dedupe.len();
                let evicted_before = dedupe.evicted();
                prop_assert!(!dedupe.observe(&env).unwrap());
                prop_assert_eq!(dedupe.len(), len_before);
                prop_assert_eq!(dedupe.evicted(), evicted_before);
                prop_assert!(dedupe.len() <= cap);
                prop_assert!(dedupe.contains(&id));
            }
        }

        if cap > 0 {
            let expected_evicted = u64::try_from(count.saturating_sub(cap)).unwrap();
            prop_assert_eq!(dedupe.evicted(), expected_evicted);
            prop_assert_eq!(dedupe.len(), count.min(cap));
            for old_id in ids.iter().take(count.saturating_sub(cap)) {
                prop_assert!(!dedupe.contains(old_id));
            }
            for kept_id in ids.iter().skip(count.saturating_sub(cap)) {
                prop_assert!(dedupe.contains(kept_id));
            }
        }
    }

    #[test]
    fn inline_content_over_bound_is_rejected(extra in 1_usize..=64_usize) {
        let origin = signing_key_from_seed(7);
        let oversized = vec![0xAB_u8; MAX_INLINE_CONTENT_BYTES + extra];
        let res = ChainedEnvelope::signed(
            &origin,
            "grp",
            0,
            Vec::new(),
            "blob",
            ChainedContent::Inline { bytes: oversized },
            1_000,
        );
        prop_assert!(res.is_err());
    }
}
