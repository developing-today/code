//! Property-based audit suite for `id_sync::chained_message` (run 20261229-212543).
//!
//! Covers origin-signed envelope round-trips, `message_id` invariance across hop
//! chains, structural boundary rejections (`MAX_INLINE_CONTENT_BYTES`,
//! `MAX_TEXT_BYTES`, `MAX_PREDECESSORS`), hop-chain loop/cap/linkage enforcement,
//! and `DedupeSet` bounded FIFO eviction invariants.

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    CHAINED_MESSAGE_KIND, ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet,
    MAX_INLINE_CONTENT_BYTES, MAX_PREDECESSORS, MAX_TEXT_BYTES, RelayRefusal, RelayedMessage,
    chain_contains_relay, check_hop_chain, relay_refusal,
};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn signing_key(seed: u8) -> SigningKey {
    let mut bytes = [0_u8; 32];
    bytes.fill(seed.max(1));
    SigningKey::from_bytes(&bytes)
}

fn hex_64(byte: u8) -> String {
    let mut out = String::with_capacity(64);
    for _ in 0..32 {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn envelope_roundtrip_tamper_detection_and_hop_chain_invariants(
        origin_seed in 1_u8..=180,
        seq in any::<u64>(),
        at in any::<u64>(),
        group in "[a-z0-9_-]{1,24}",
        class in "[a-z0-9._-]{1,24}",
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        hop_count in 0_usize..=DEFAULT_MAX_HOPS,
    ) {
        let Ok(env) = ChainedEnvelope::signed(
            &signing_key(origin_seed),
            &group,
            seq,
            Vec::new(),
            &class,
            ChainedContent::Inline { bytes: payload },
            at,
        ) else {
            return Err(TestCaseError::fail("ChainedEnvelope::signed failed"));
        };

        prop_assert!(env.verify().is_ok());
        let Ok(id) = env.message_id() else {
            return Err(TestCaseError::fail("message_id failed"));
        };
        prop_assert_eq!(id.len(), 64);

        // JSON round-trip preserves exact struct and message_id.
        let Ok(json) = serde_json::to_string(&env) else {
            return Err(TestCaseError::fail("serde_json::to_string failed"));
        };
        let Ok(decoded) = serde_json::from_str::<ChainedEnvelope>(&json) else {
            return Err(TestCaseError::fail("serde_json::from_str failed"));
        };
        prop_assert_eq!(&decoded, &env);
        prop_assert_eq!(decoded.message_id().ok(), Some(id.clone()));

        // Tampering with sequence breaks origin signature verification.
        let mut tampered = env.clone();
        tampered.sequence = tampered.sequence.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());

        // Appending distinct relay hops keeps message_id invariant and passes checks.
        let mut relayed = RelayedMessage::new(env);
        for i in 0..hop_count {
            let Ok(relay_seed) = u8::try_from(190 + i) else {
                return Err(TestCaseError::fail("relay_seed overflow"));
            };
            let relay_key = signing_key(relay_seed);
            let Ok(hop) = relayed.append_hop(&relay_key, at.saturating_add(1)) else {
                return Err(TestCaseError::fail("append_hop failed"));
            };
            prop_assert!(chain_contains_relay(&relayed.hops, &hop.relay));
            prop_assert_eq!(
                relay_refusal(&relayed.hops, &hop.relay, DEFAULT_MAX_HOPS + 1),
                Some(RelayRefusal::AlreadyInChain)
            );
        }
        prop_assert_eq!(relayed.message_id().ok(), Some(id.clone()));
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());
        prop_assert!(check_hop_chain(&id, &relayed.hops, DEFAULT_MAX_HOPS).is_ok());

        // When chain reaches cap, even an unseen relay receives CapReached.
        if hop_count == DEFAULT_MAX_HOPS {
            prop_assert_eq!(
                relay_refusal(&relayed.hops, &hex_64(0xFE), DEFAULT_MAX_HOPS),
                Some(RelayRefusal::CapReached)
            );
        }
    }

    #[test]
    fn blob_content_envelope_verifies_and_rejects_oversized_inline_or_text(
        origin_seed in 1_u8..=180,
        hash_byte in any::<u8>(),
        blob_size in any::<u64>(),
        seq in any::<u64>(),
        at in any::<u64>(),
    ) {
        let blob_hash = hex_64(hash_byte);
        let Ok(env) = ChainedEnvelope::signed(
            &signing_key(origin_seed),
            "grp",
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Blob {
                hash: blob_hash,
                size: blob_size,
            },
            at,
        ) else {
            return Err(TestCaseError::fail("blob ChainedEnvelope::signed failed"));
        };
        prop_assert!(env.verify().is_ok());

        // Oversized inline payload must be refused.
        let oversized = vec![0_u8; MAX_INLINE_CONTENT_BYTES + 1];
        let res = ChainedEnvelope::signed(
            &signing_key(origin_seed),
            "grp",
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: oversized },
            at,
        );
        prop_assert!(res.is_err());

        // Oversized group name (> MAX_TEXT_BYTES) must be refused.
        let long_group = "g".repeat(MAX_TEXT_BYTES + 1);
        let res_group = ChainedEnvelope::signed(
            &signing_key(origin_seed),
            &long_group,
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: Vec::new() },
            at,
        );
        prop_assert!(res_group.is_err());
    }

    #[test]
    fn dedupe_set_bounded_fifo_eviction_and_duplicate_suppression(
        cap in 1_usize..=8,
        total in 1_usize..=20,
    ) {
        let key = signing_key(7);
        let mut set = DedupeSet::with_capacity(cap);
        prop_assert_eq!(set.capacity(), cap);
        prop_assert!(set.is_empty());

        let mut ids = Vec::with_capacity(total);
        for i in 0..total {
            let Ok(seq) = u64::try_from(i) else {
                return Err(TestCaseError::fail("seq conversion failed"));
            };
            let Ok(env) = ChainedEnvelope::signed(
                &key,
                "dedupe-grp",
                seq,
                Vec::new(),
                "durable",
                ChainedContent::Inline { bytes: vec![1, 2, 3] },
                1_700_000_000_000,
            ) else {
                return Err(TestCaseError::fail("sign failed"));
            };
            let Ok(id) = env.message_id() else {
                return Err(TestCaseError::fail("message_id failed"));
            };
            // First observation is fresh (true); immediate repeat is suppressed (false).
            prop_assert_eq!(set.observe(&env).ok(), Some(true));
            prop_assert_eq!(set.observe(&env).ok(), Some(false));
            prop_assert!(set.contains(&id));
            ids.push(id);
        }

        let expected_len = total.min(cap);
        let Ok(expected_evicted) = u64::try_from(total.saturating_sub(cap)) else {
            return Err(TestCaseError::fail("evicted conversion failed"));
        };
        prop_assert_eq!(set.len(), expected_len);
        prop_assert_eq!(set.evicted(), expected_evicted);

        // Oldest entries beyond capacity were evicted; newest `cap` entries remain.
        let split = total.saturating_sub(cap);
        for evicted_id in &ids[..split] {
            prop_assert!(!set.contains(evicted_id));
        }
        for retained_id in &ids[split..] {
            prop_assert!(set.contains(retained_id));
        }
    }
}

#[test]
fn chained_message_kind_and_max_predecessors_rejection() {
    assert_eq!(CHAINED_MESSAGE_KIND, "chained.message");
    let key = signing_key(9);
    let too_many_preds: Vec<String> = (0..=MAX_PREDECESSORS)
        .map(|i| {
            let mut s = String::with_capacity(64);
            let _ = write!(&mut s, "{i:064x}");
            s
        })
        .collect();
    let res = ChainedEnvelope::signed(
        &key,
        "grp",
        1,
        too_many_preds,
        "durable",
        ChainedContent::Inline { bytes: Vec::new() },
        1_700_000_000_000,
    );
    assert!(res.is_err());
}
