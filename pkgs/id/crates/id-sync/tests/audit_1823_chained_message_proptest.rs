//! Property-based tests for `id_sync::chained_message`:
//! origin-signed `ChainedEnvelope` verification and message-ID invariance
//! across relay hops, hop-chain cap and loop/self-hop refusal, and bounded
//! `DedupeSet` eviction and fork-preservation invariants.

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet, MAX_INLINE_CONTENT_BYTES,
    RelayRefusal, RelayedMessage, chain_contains_relay, check_hop_chain, relay_refusal,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn envelope_message_id_is_invariant_across_relay_hops_and_hop_corruption(
        origin_seed in any::<[u8; 32]>(),
        relay_seeds in prop::collection::vec(any::<[u8; 32]>(), 1..=DEFAULT_MAX_HOPS),
        group in "[a-z][a-z0-9_-]{1,20}",
        class in "[a-z][a-z0-9_-]{1,12}",
        seq in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..256),
        at in 1_000u64..1_000_000_000,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let env = match ChainedEnvelope::signed(
            &origin_key,
            &group,
            seq,
            Vec::new(),
            &class,
            ChainedContent::Inline { bytes: payload },
            at,
        ) {
            Ok(e) => e,
            Err(err) => return Err(TestCaseError::fail(format!("signed failed: {err:#}"))),
        };
        prop_assert!(env.verify().is_ok());
        let direct_id = match env.message_id() {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("message_id failed: {err:#}"))),
        };

        let mut relayed = RelayedMessage::new(env);
        let mut unique_relays = std::collections::HashSet::new();
        for (idx, seed) in relay_seeds.iter().enumerate() {
            let rk = SigningKey::from_bytes(seed);
            let relay_hex = format!(
                "{}",
                rk.verifying_key()
                    .to_bytes()
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
            );
            if !unique_relays.insert(relay_hex.clone()) {
                continue;
            }
            let ts = at.saturating_add(u64::try_from(idx + 1).unwrap_or(1));
            let hop = match relayed.append_hop(&rk, ts) {
                Ok(h) => h,
                Err(err) => return Err(TestCaseError::fail(format!("append_hop failed: {err:#}"))),
            };
            prop_assert!(chain_contains_relay(&relayed.hops, &hop.relay));
            prop_assert_eq!(
                relay_refusal(&relayed.hops, &hop.relay, DEFAULT_MAX_HOPS),
                Some(RelayRefusal::AlreadyInChain)
            );
        }

        let relayed_id = match relayed.message_id() {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("relayed message_id failed: {err:#}"))),
        };
        prop_assert_eq!(&relayed_id, &direct_id);
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());
        prop_assert!(check_hop_chain(&direct_id, &relayed.hops, DEFAULT_MAX_HOPS).is_ok());

        // Corrupting hop metadata never invalidates the origin envelope or changes its message_id.
        if let Some(first_hop) = relayed.hops.first_mut() {
            first_hop.signature = "00".repeat(64);
            prop_assert!(relayed.check_hops().is_err());
            prop_assert!(relayed.verify_envelope().is_ok());
            let after_corrupt = match relayed.message_id() {
                Ok(id) => id,
                Err(err) => return Err(TestCaseError::fail(format!("message_id failed: {err:#}"))),
            };
            prop_assert_eq!(after_corrupt, direct_id);
        }
    }

    #[test]
    fn dedupe_set_preserves_forks_and_respects_capacity_bound(
        origin_seed in any::<[u8; 32]>(),
        cap in 1usize..8,
        count in 2usize..14,
    ) {
        let key = SigningKey::from_bytes(&origin_seed);
        let mut dedupe = DedupeSet::with_capacity(cap);
        prop_assert_eq!(dedupe.capacity(), cap);
        prop_assert!(dedupe.is_empty());

        for idx in 0..count {
            let seq = u64::try_from(idx).unwrap_or(0);
            let env = match ChainedEnvelope::signed(
                &key,
                "grp",
                seq,
                Vec::new(),
                "durable",
                ChainedContent::Inline {
                    bytes: vec![u8::try_from(idx % 251).unwrap_or(0)],
                },
                1_000u64.saturating_add(seq),
            ) {
                Ok(e) => e,
                Err(err) => return Err(TestCaseError::fail(format!("signed failed: {err:#}"))),
            };

            let first = match dedupe.observe(&env) {
                Ok(v) => v,
                Err(err) => return Err(TestCaseError::fail(format!("observe failed: {err:#}"))),
            };
            prop_assert!(first, "first observation of distinct envelope must return true");

            let second = match dedupe.observe(&env) {
                Ok(v) => v,
                Err(err) => return Err(TestCaseError::fail(format!("re-observe failed: {err:#}"))),
            };
            prop_assert!(!second, "duplicate observation must return false");
            prop_assert!(dedupe.len() <= cap);
        }

        let expected_evicted = u64::try_from(count.saturating_sub(cap)).unwrap_or(0);
        prop_assert_eq!(dedupe.evicted(), expected_evicted);
    }

    #[test]
    fn hop_cap_refusal_triggers_at_exact_max_hops(
        origin_seed in any::<[u8; 32]>(),
        max_hops in 1usize..=DEFAULT_MAX_HOPS,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let env = match ChainedEnvelope::signed(
            &origin_key,
            "grp-cap",
            1,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: vec![1, 2, 3] },
            5_000,
        ) {
            Ok(e) => e,
            Err(err) => return Err(TestCaseError::fail(format!("signed failed: {err:#}"))),
        };
        let mut relayed = RelayedMessage::new(env);
        for i in 0..max_hops {
            let mut seed = [0u8; 32];
            seed[0] = u8::try_from(i + 1).unwrap_or(1);
            let rk = SigningKey::from_bytes(&seed);
            let ts = 5_000u64.saturating_add(u64::try_from(i + 1).unwrap_or(1));
            if let Err(err) = relayed.append_hop(&rk, ts) {
                return Err(TestCaseError::fail(format!("append_hop failed: {err:#}")));
            }
        }
        let fresh_relay = "ff".repeat(32);
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &fresh_relay, max_hops),
            Some(RelayRefusal::CapReached)
        );
    }
}

#[test]
fn inline_content_above_bound_is_rejected() {
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let oversized = vec![0xAAu8; MAX_INLINE_CONTENT_BYTES + 1];
    assert!(
        ChainedEnvelope::signed(
            &key,
            "grp",
            1,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: oversized },
            1_000,
        )
        .is_err()
    );
}
