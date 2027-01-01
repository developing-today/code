//! Property-based tests for `id_sync::discovery_client` (Refs #10709).
//!
//! Covers `ClientDiscoveryConfig` defaults, deduplicated ordered registry subscriptions,
//! idempotent unsubscription, relay/facts builder flags and disclosure contract, and
//! `pkarr_publishable` / `registry_listable` visibility invariants.

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

fn key_strategy() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn visibility_opt_strategy() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

proptest! {
    #[test]
    fn fresh_self_host_and_hosted_with_curated_defaults(curated_key in key_strategy()) {
        let fresh = ClientDiscoveryConfig::fresh_self_host();
        prop_assert_eq!(&fresh, &ClientDiscoveryConfig::default());
        prop_assert!(fresh.is_invite_only());
        prop_assert_eq!(fresh.subscription_count(), 0);
        prop_assert!(!fresh.is_subscribed(&curated_key));
        prop_assert!(!fresh.relay_required);
        prop_assert!(!fresh.facts_required);
        prop_assert!(fresh.allows_direct_connections());
        prop_assert_eq!(fresh.relay_disclosure(), None);

        let hosted = ClientDiscoveryConfig::hosted_with_curated(curated_key);
        prop_assert!(!hosted.is_invite_only());
        prop_assert_eq!(hosted.subscription_count(), 1);
        prop_assert!(hosted.is_subscribed(&curated_key));
        prop_assert_eq!(&hosted.subscribed_registries, &vec![curated_key]);
        prop_assert!(!hosted.relay_required);
        prop_assert!(!hosted.facts_required);
        prop_assert!(hosted.allows_direct_connections());
        prop_assert_eq!(hosted.relay_disclosure(), None);
    }

    #[test]
    fn subscribe_deduplicates_and_preserves_first_seen_order(
        keys in prop::collection::vec(key_strategy(), 0..20),
        probe in key_strategy(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let mut expected: Vec<[u8; 32]> = Vec::new();

        for &key in &keys {
            cfg.subscribe(key);
            if !expected.contains(&key) {
                expected.push(key);
            }
        }

        prop_assert_eq!(&cfg.subscribed_registries, &expected);
        prop_assert_eq!(cfg.subscription_count(), expected.len());
        prop_assert_eq!(cfg.is_invite_only(), expected.is_empty());
        prop_assert_eq!(cfg.is_subscribed(&probe), expected.contains(&probe));

        // Re-subscribing every existing key is a complete no-op.
        for &key in &expected {
            cfg.subscribe(key);
        }
        prop_assert_eq!(&cfg.subscribed_registries, &expected);
    }

    #[test]
    fn unsubscribe_is_idempotent_and_preserves_remaining_order(
        initial in prop::collection::vec(key_strategy(), 1..12),
        remove_mask in prop::collection::vec(any::<bool>(), 12),
        absent_key in key_strategy(),
    ) {
        prop_assume!(!initial.contains(&absent_key));

        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let mut unique: Vec<[u8; 32]> = Vec::new();
        for &k in &initial {
            cfg.subscribe(k);
            if !unique.contains(&k) {
                unique.push(k);
            }
        }

        // Unsubscribing an absent key changes nothing.
        let before_absent = cfg.clone();
        cfg.unsubscribe(&absent_key);
        prop_assert_eq!(&cfg, &before_absent);

        let mut expected_remaining = Vec::new();
        for (idx, &k) in unique.iter().enumerate() {
            let should_remove = remove_mask.get(idx).copied().unwrap_or(false);
            if should_remove {
                cfg.unsubscribe(&k);
                cfg.unsubscribe(&k);
            } else {
                expected_remaining.push(k);
            }
        }

        prop_assert_eq!(&cfg.subscribed_registries, &expected_remaining);
        prop_assert_eq!(cfg.subscription_count(), expected_remaining.len());
        prop_assert_eq!(cfg.is_invite_only(), expected_remaining.is_empty());

        for &k in &expected_remaining {
            cfg.unsubscribe(&k);
        }
        prop_assert!(cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 0);
    }

    #[test]
    fn relay_and_facts_builders_and_disclosure_contract(
        keys in prop::collection::vec(key_strategy(), 0..6),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for &k in &keys {
            base.subscribe(k);
        }
        let expected_regs = base.subscribed_registries.clone();

        let configured = base
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);

        prop_assert_eq!(&configured.subscribed_registries, &expected_regs);
        prop_assert_eq!(configured.relay_required, relay_required);
        prop_assert_eq!(configured.facts_required, facts_required);
        prop_assert_eq!(
            configured.allows_direct_connections(),
            direct_connections_allowed(relay_required)
        );
        prop_assert_eq!(configured.allows_direct_connections(), !relay_required);

        if relay_required {
            prop_assert_eq!(configured.relay_disclosure(), Some(RELAY_REQUIRED_DISCLOSURE));
        } else {
            prop_assert_eq!(configured.relay_disclosure(), None);
        }
    }

    #[test]
    fn visibility_publishability_and_listability_invariants(vis in visibility_opt_strategy()) {
        let publishable = pkarr_publishable(vis);
        let listable = registry_listable(vis);

        if listable {
            prop_assert!(publishable);
        }
        match vis {
            None => {
                prop_assert!(!publishable);
                prop_assert!(!listable);
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(publishable);
                prop_assert!(!listable);
            }
            Some(Visibility::Listed) => {
                prop_assert!(publishable);
                prop_assert!(listable);
            }
        }
    }
}
