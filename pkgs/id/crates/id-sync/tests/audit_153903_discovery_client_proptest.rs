//! Property-based audit tests for [`id_sync::discovery_client`].
//!
//! Covers full 256-bit registry key bit-sensitivity, `hosted_with_curated`
//! constructor equivalence, builder commutativity and state isolation,
//! re-insertion tail ordering, direct `pub` field duplicate-purge resilience,
//! visibility lattice monotonicity, and relay disclosure bijection.

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

fn visibility_strategy() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

const fn visibility_rank(vis: Option<Visibility>) -> u8 {
    match vis {
        None => 0,
        Some(Visibility::Unlisted) => 1,
        Some(Visibility::Listed) => 2,
    }
}

fn flip_bit(mut key: [u8; 32], bit_index: usize) -> [u8; 32] {
    let byte_idx = (bit_index / 8) % 32;
    let bit_mask = 1_u8 << (bit_index % 8);
    if let Some(slot) = key.get_mut(byte_idx) {
        *slot ^= bit_mask;
    }
    key
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// Flipping any single bit across a 256-bit registry key produces a
    /// distinct subscription entry; insertion order and selective removal
    /// must distinguish full 32-byte keys without prefix truncation.
    #[test]
    fn full_256bit_single_bit_flip_keys_remain_distinct(
        key in any::<[u8; 32]>(),
        bit_index in 0usize..256,
    ) {
        let flipped = flip_bit(key, bit_index);
        prop_assert_ne!(key, flipped);

        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 0);

        cfg.subscribe(key);
        cfg.subscribe(flipped);
        prop_assert_eq!(cfg.subscription_count(), 2);
        prop_assert!(!cfg.is_invite_only());
        prop_assert!(cfg.is_subscribed(&key));
        prop_assert!(cfg.is_subscribed(&flipped));
        prop_assert_eq!(cfg.subscribed_registries.as_slice(), &[key, flipped]);

        cfg.unsubscribe(&key);
        prop_assert_eq!(cfg.subscription_count(), 1);
        prop_assert!(!cfg.is_subscribed(&key));
        prop_assert!(cfg.is_subscribed(&flipped));
        prop_assert_eq!(cfg.subscribed_registries.as_slice(), &[flipped]);

        cfg.unsubscribe(&flipped);
        prop_assert!(cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 0);
    }

    /// `hosted_with_curated(key)` is strictly equivalent to starting from
    /// `fresh_self_host()` (or `Default::default()`) and subscribing to `key`.
    #[test]
    fn hosted_with_curated_equals_fresh_self_host_then_subscribe(
        curated in any::<[u8; 32]>(),
    ) {
        let hosted = ClientDiscoveryConfig::hosted_with_curated(curated);

        let mut manual = ClientDiscoveryConfig::fresh_self_host();
        prop_assert_eq!(&manual, &ClientDiscoveryConfig::default());
        manual.subscribe(curated);

        prop_assert_eq!(&hosted, &manual);
        prop_assert!(!hosted.is_invite_only());
        prop_assert_eq!(hosted.subscription_count(), 1);
        prop_assert!(hosted.is_subscribed(&curated));
        prop_assert!(hosted.allows_direct_connections());
        prop_assert!(!hosted.facts_required);
        prop_assert_eq!(hosted.relay_disclosure(), None);
    }

    /// `with_relay_required` and `with_facts_required` commute, obey
    /// last-write-wins semantics, and never mutate `subscribed_registries`.
    #[test]
    fn policy_builders_commute_and_preserve_subscriptions(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        relay_first in any::<bool>(),
        relay_second in any::<bool>(),
        facts_first in any::<bool>(),
        facts_second in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for key in &keys {
            base.subscribe(*key);
        }
        let expected_regs = base.subscribed_registries.clone();

        let order_a = base
            .clone()
            .with_relay_required(relay_first)
            .with_facts_required(facts_first)
            .with_relay_required(relay_second)
            .with_facts_required(facts_second);

        let order_b = base
            .with_facts_required(facts_first)
            .with_relay_required(relay_first)
            .with_facts_required(facts_second)
            .with_relay_required(relay_second);

        prop_assert_eq!(&order_a, &order_b);
        prop_assert_eq!(&order_a.subscribed_registries, &expected_regs);
        prop_assert_eq!(order_a.relay_required, relay_second);
        prop_assert_eq!(order_a.facts_required, facts_second);
        prop_assert_eq!(
            order_a.allows_direct_connections(),
            direct_connections_allowed(relay_second),
        );
        prop_assert_eq!(order_a.relay_disclosure().is_some(), relay_second);
    }

    /// Even if a caller directly injects duplicate keys into the `pub`
    /// `subscribed_registries` vector, `subscribe` does not append another
    /// copy and a single `unsubscribe` purges all occurrences cleanly.
    #[test]
    fn direct_field_duplicate_injection_is_purged_by_unsubscribe(
        dup_key in any::<[u8; 32]>(),
        prefix in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        suffix in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        dup_copies in 2usize..=5,
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let mut expected_remaining = Vec::new();

        for key in &prefix {
            cfg.subscribed_registries.push(*key);
            if *key != dup_key {
                expected_remaining.push(*key);
            }
        }
        for _ in 0..dup_copies {
            cfg.subscribed_registries.push(dup_key);
        }
        for key in &suffix {
            cfg.subscribed_registries.push(*key);
            if *key != dup_key {
                expected_remaining.push(*key);
            }
        }

        let len_before = cfg.subscription_count();
        prop_assert!(cfg.is_subscribed(&dup_key));

        // `subscribe` sees the existing key and refuses to grow the vector.
        cfg.subscribe(dup_key);
        prop_assert_eq!(cfg.subscription_count(), len_before);

        // Single `unsubscribe` removes all duplicate occurrences via `retain`.
        cfg.unsubscribe(&dup_key);
        prop_assert!(!cfg.is_subscribed(&dup_key));
        prop_assert_eq!(&cfg.subscribed_registries, &expected_remaining);
        prop_assert_eq!(cfg.subscription_count(), expected_remaining.len());
        prop_assert_eq!(cfg.is_invite_only(), expected_remaining.is_empty());
    }

    /// Unsubscribing an existing key and re-subscribing it moves that key
    /// strictly to the tail while preserving relative order of all others.
    #[test]
    fn unsubscribe_then_resubscribe_moves_key_to_tail(
        raw_keys in prop::collection::vec(any::<[u8; 32]>(), 2..=12),
        pick_seed in any::<usize>(),
    ) {
        let mut unique = Vec::new();
        for key in raw_keys {
            if !unique.contains(&key) {
                unique.push(key);
            }
        }
        prop_assume!(unique.len() >= 2);

        let target_idx = pick_seed % unique.len();
        let Some(&target) = unique.get(target_idx) else {
            prop_assert!(false, "target_idx must be in bounds");
            return Ok(());
        };

        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for &key in &unique {
            cfg.subscribe(key);
        }

        cfg.unsubscribe(&target);
        cfg.subscribe(target);

        let mut expected: Vec<[u8; 32]> = unique
            .into_iter()
            .filter(|k| *k != target)
            .collect();
        expected.push(target);

        prop_assert_eq!(&cfg.subscribed_registries, &expected);
        prop_assert_eq!(cfg.subscribed_registries.last(), Some(&target));
        prop_assert_eq!(cfg.subscription_count(), expected.len());
    }

    /// Visibility predicates form a monotone lattice over
    /// `None < Some(Unlisted) < Some(Listed)` with `None` undiscoverable
    /// at every layer and `registry_listable => pkarr_publishable`.
    #[test]
    fn visibility_lattice_is_monotone_and_private_is_bottom(
        vis_a in visibility_strategy(),
        vis_b in visibility_strategy(),
    ) {
        if visibility_rank(vis_a) <= visibility_rank(vis_b) {
            prop_assert!(!pkarr_publishable(vis_a) || pkarr_publishable(vis_b));
            prop_assert!(!registry_listable(vis_a) || registry_listable(vis_b));
        }
        if registry_listable(vis_a) {
            prop_assert!(pkarr_publishable(vis_a));
        }
        if vis_a.is_none() {
            prop_assert!(!pkarr_publishable(vis_a));
            prop_assert!(!registry_listable(vis_a));
        }
    }

    /// `relay_disclosure()` is `Some(RELAY_REQUIRED_DISCLOSURE)` iff direct
    /// connections are disallowed, independently of `facts_required` and
    /// registry subscriptions.
    #[test]
    fn relay_disclosure_and_direct_connection_bijection(
        curated in prop::option::of(any::<[u8; 32]>()),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let base = match curated {
            Some(key) => ClientDiscoveryConfig::hosted_with_curated(key),
            None => ClientDiscoveryConfig::fresh_self_host(),
        };
        let cfg = base
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);

        prop_assert_eq!(cfg.allows_direct_connections(), !relay_required);
        prop_assert_eq!(
            cfg.allows_direct_connections(),
            direct_connections_allowed(relay_required),
        );

        match cfg.relay_disclosure() {
            Some(msg) => {
                prop_assert!(relay_required);
                prop_assert!(!cfg.allows_direct_connections());
                prop_assert_eq!(msg, RELAY_REQUIRED_DISCLOSURE);
                prop_assert!(!msg.is_empty());
                prop_assert!(msg.contains("relay"));
                prop_assert!(msg.contains("IP"));
            }
            None => {
                prop_assert!(!relay_required);
                prop_assert!(cfg.allows_direct_connections());
            }
        }
    }
}
