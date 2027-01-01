//! Property-based tests for `id_sync::discovery_client`
//! (Run 235, Refs #10709).

use std::collections::BTreeSet;

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

fn arb_optional_visibility() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

#[test]
fn visibility_and_relay_disclosure_truth_tables() {
    assert!(!pkarr_publishable(None));
    assert!(pkarr_publishable(Some(Visibility::Unlisted)));
    assert!(pkarr_publishable(Some(Visibility::Listed)));

    assert!(!registry_listable(None));
    assert!(!registry_listable(Some(Visibility::Unlisted)));
    assert!(registry_listable(Some(Visibility::Listed)));

    assert!(direct_connections_allowed(false));
    assert!(!direct_connections_allowed(true));
    assert!(RELAY_REQUIRED_DISCLOSURE.contains("Relay-required"));
    assert!(RELAY_REQUIRED_DISCLOSURE.contains("IP"));
}

proptest! {
    #[test]
    fn visibility_listable_implies_publishable(vis in arb_optional_visibility()) {
        if registry_listable(vis) {
            prop_assert!(pkarr_publishable(vis));
        }
        prop_assert_eq!(pkarr_publishable(vis), vis.is_some());
        prop_assert_eq!(registry_listable(vis), vis == Some(Visibility::Listed));
    }

    #[test]
    fn fresh_and_hosted_constructors_and_builder_flags(
        curated in any::<[u8; 32]>(),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let fresh = ClientDiscoveryConfig::fresh_self_host();
        prop_assert_eq!(fresh.clone(), ClientDiscoveryConfig::default());
        prop_assert!(fresh.is_invite_only());
        prop_assert_eq!(fresh.subscription_count(), 0);
        prop_assert!(fresh.allows_direct_connections());
        prop_assert_eq!(fresh.relay_disclosure(), None);

        let hosted = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(!hosted.is_invite_only());
        prop_assert_eq!(hosted.subscription_count(), 1);
        prop_assert!(hosted.is_subscribed(&curated));
        prop_assert!(hosted.allows_direct_connections());

        let configured = fresh
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        prop_assert_eq!(configured.relay_required, relay_required);
        prop_assert_eq!(configured.facts_required, facts_required);
        prop_assert_eq!(
            configured.allows_direct_connections(),
            direct_connections_allowed(relay_required)
        );
        prop_assert_eq!(
            configured.allows_direct_connections(),
            !relay_required
        );
        prop_assert_eq!(
            configured.relay_disclosure(),
            if relay_required {
                Some(RELAY_REQUIRED_DISCLOSURE)
            } else {
                None
            }
        );
    }

    #[test]
    fn subscribe_and_unsubscribe_preserve_first_seen_uniqueness(
        keys in proptest::collection::vec(any::<[u8; 32]>(), 0..=24),
        remove_idx in 0usize..=24,
        probe in any::<[u8; 32]>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let mut seen = BTreeSet::new();

        for key in &keys {
            cfg.subscribe(*key);
            seen.insert(*key);
            prop_assert!(cfg.is_subscribed(key));
            prop_assert_eq!(cfg.subscription_count(), seen.len());
            prop_assert_eq!(cfg.is_invite_only(), seen.is_empty());
        }

        // Subscribing to every key a second time is strictly a no-op.
        let snapshot = cfg.subscribed_registries.clone();
        for key in &keys {
            cfg.subscribe(*key);
        }
        prop_assert_eq!(&cfg.subscribed_registries, &snapshot);

        // Removing an absent key is a no-op when probe is not subscribed.
        if !seen.contains(&probe) {
            cfg.unsubscribe(&probe);
            prop_assert_eq!(&cfg.subscribed_registries, &snapshot);
        }

        // Removing a subscribed key removes it cleanly and decrements count by 1.
        if !cfg.subscribed_registries.is_empty() {
            let victim = cfg.subscribed_registries[remove_idx % cfg.subscribed_registries.len()];
            cfg.unsubscribe(&victim);
            seen.remove(&victim);
            prop_assert!(!cfg.is_subscribed(&victim));
            prop_assert_eq!(cfg.subscription_count(), seen.len());
            prop_assert_eq!(cfg.is_invite_only(), seen.is_empty());
        }
    }
}
