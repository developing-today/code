//! Integration property-based tests for `id_sync::discovery_client`.
//!
//! Covers builder methods (`with_relay_required`, `with_facts_required`),
//! query helpers (`is_invite_only`, `subscription_count`,
//! `allows_direct_connections`, `relay_disclosure`), and visibility policy
//! invariants (`Refs #10709`, `Refs #15646`, `Refs #18843`).

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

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

#[test]
fn relay_required_disclosure_states_ip_exposure() {
    assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
    assert!(RELAY_REQUIRED_DISCLOSURE.is_ascii());
    assert!(RELAY_REQUIRED_DISCLOSURE.contains("expose your IP"));
}

proptest! {
    #[test]
    fn builders_preserve_other_fields_and_drive_policy_helpers(
        curated in prop::option::of(any::<[u8; 32]>()),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let base = match curated {
            Some(key) => ClientDiscoveryConfig::hosted_with_curated(key),
            None => ClientDiscoveryConfig::fresh_self_host(),
        };
        let updated = base
            .clone()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);

        prop_assert_eq!(&updated.subscribed_registries, &base.subscribed_registries);
        prop_assert_eq!(updated.relay_required, relay_required);
        prop_assert_eq!(updated.facts_required, facts_required);
        prop_assert_eq!(
            updated.allows_direct_connections(),
            direct_connections_allowed(relay_required)
        );
        prop_assert_eq!(updated.allows_direct_connections(), !relay_required);
        prop_assert_eq!(
            updated.relay_disclosure(),
            if relay_required {
                Some(RELAY_REQUIRED_DISCLOSURE)
            } else {
                None
            }
        );

        let expected_count = usize::from(curated.is_some());
        prop_assert_eq!(updated.subscription_count(), expected_count);
        prop_assert_eq!(updated.is_invite_only(), expected_count == 0);
    }

    #[test]
    fn subscription_count_and_invite_only_track_unique_keys(
        keys in prop::collection::vec(0u8..12, 0..32),
        remove_keys in prop::collection::vec(0u8..12, 0..16),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        let mut expected: BTreeSet<[u8; 32]> = BTreeSet::new();

        for b in keys {
            let key = [b; 32];
            config.subscribe(key);
            expected.insert(key);
            prop_assert_eq!(config.subscription_count(), expected.len());
            prop_assert_eq!(config.is_invite_only(), expected.is_empty());
            prop_assert!(config.is_subscribed(&key));
        }

        for b in remove_keys {
            let key = [b; 32];
            config.unsubscribe(&key);
            expected.remove(&key);
            prop_assert_eq!(config.subscription_count(), expected.len());
            prop_assert_eq!(config.is_invite_only(), expected.is_empty());
            prop_assert!(!config.is_subscribed(&key));
        }
    }

    #[test]
    fn visibility_listability_implies_pkarr_publishability(vis in visibility_strategy()) {
        if registry_listable(vis) {
            prop_assert!(pkarr_publishable(vis));
        }
        prop_assert_eq!(pkarr_publishable(vis), vis.is_some());
        prop_assert_eq!(registry_listable(vis), matches!(vis, Some(Visibility::Listed)));
    }
}
