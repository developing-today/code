//! Property-based integration tests for `id_sync::discovery_client` (Crate Audit 1A).
//!
//! Covers `ClientDiscoveryConfig` subscription deduplication and insertion-order
//! preservation, unsubscribe idempotency, invite-only invariants, relay-required
//! and facts-required builder independence, `RELAY_REQUIRED_DISCLOSURE`
//! biconditionals, and `pkarr_publishable` / `registry_listable` visibility
//! monotonicity.

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

fn arb_visibility_opt() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// Fresh self-host matches `Default` (invite-only, direct allowed, no disclosure),
    /// while `hosted_with_curated` follows exactly the curated registry key.
    #[test]
    fn constructors_satisfy_baseline_invariants(
        curated in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
    ) {
        let fresh = ClientDiscoveryConfig::fresh_self_host();
        prop_assert_eq!(&fresh, &ClientDiscoveryConfig::default());
        prop_assert!(fresh.is_invite_only());
        prop_assert_eq!(fresh.subscription_count(), 0);
        prop_assert!(fresh.allows_direct_connections());
        prop_assert_eq!(fresh.relay_disclosure(), None);
        prop_assert!(!fresh.facts_required);
        prop_assert!(!fresh.is_subscribed(&curated));

        let hosted = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(!hosted.is_invite_only());
        prop_assert_eq!(hosted.subscription_count(), 1);
        prop_assert!(hosted.is_subscribed(&curated));
        prop_assert_eq!(hosted.is_subscribed(&other), other == curated);
        prop_assert!(hosted.allows_direct_connections());
        prop_assert_eq!(hosted.relay_disclosure(), None);
        prop_assert!(!hosted.facts_required);
    }

    /// Arbitrary subscribe/unsubscribe sequences preserve first-seen insertion order,
    /// deduplicate repeats, treat unknown unsubscribes as no-ops, and keep
    /// `subscription_count` and `is_invite_only` exact against a reference model.
    #[test]
    fn subscribe_unsubscribe_matches_ordered_set_model(
        ops in prop::collection::vec((any::<bool>(), 0_u8..12_u8), 0..=64),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        let mut expected: Vec<[u8; 32]> = Vec::new();

        for (is_sub, key_tag) in ops {
            let key = [key_tag; 32];
            if is_sub {
                config.subscribe(key);
                if !expected.contains(&key) {
                    expected.push(key);
                }
            } else {
                config.unsubscribe(&key);
                expected.retain(|k| k != &key);
            }

            prop_assert_eq!(&config.subscribed_registries, &expected);
            prop_assert_eq!(config.subscription_count(), expected.len());
            prop_assert_eq!(config.is_invite_only(), expected.is_empty());
            prop_assert_eq!(config.is_subscribed(&key), expected.contains(&key));
        }

        // Unsubscribing every present key returns the config to invite-only.
        for key in expected {
            config.unsubscribe(&key);
            config.unsubscribe(&key);
        }
        prop_assert!(config.is_invite_only());
        prop_assert_eq!(config.subscription_count(), 0);
    }

    /// `with_relay_required` and `with_facts_required` toggle only their own
    /// flags without altering subscriptions, and `relay_disclosure` /
    /// `allows_direct_connections` / `direct_connections_allowed` stay consistent.
    #[test]
    fn builder_flags_are_independent_and_disclosure_is_exact(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for key in keys {
            base.subscribe(key);
        }
        let expected_subs = base.subscribed_registries.clone();

        let configured = base
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);

        prop_assert_eq!(&configured.subscribed_registries, &expected_subs);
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

    /// Visibility predicates satisfy strict containment: private (`None`) is
    /// neither pkarr-publishable nor registry-listable, `Unlisted` is pkarr-only,
    /// and `registry_listable(v)` always implies `pkarr_publishable(v)`.
    #[test]
    fn visibility_predicates_satisfy_containment_invariants(
        vis in arb_visibility_opt(),
    ) {
        let pkarr = pkarr_publishable(vis);
        let listable = registry_listable(vis);

        if listable {
            prop_assert!(pkarr);
        }
        match vis {
            None => {
                prop_assert!(!pkarr);
                prop_assert!(!listable);
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(pkarr);
                prop_assert!(!listable);
            }
            Some(Visibility::Listed) => {
                prop_assert!(pkarr);
                prop_assert!(listable);
            }
        }
    }
}
