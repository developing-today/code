//! Property-based tests for `discovery_client`, `discovery_join`, and `discovery_resolver`
//! subscription deduplication, visibility gates, join routing disclosures, and arbitration.

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FactsState, JoinRoute, route_for,
};
use id_sync::discovery_resolver::{Layer, Offer, arbitrate};
use proptest::prelude::*;

proptest! {
    #[test]
    fn discovery_client_subscriptions_deduplicate_and_visibility_gates_hold(
        keys in prop::collection::vec(prop::array::uniform32(any::<u8>()), 0..8),
        curated in prop::array::uniform32(any::<u8>()),
        relay_required in any::<bool>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(cfg.subscribed_registries.is_empty());

        for k in &keys {
            cfg.subscribe(*k);
            cfg.subscribe(*k);
            prop_assert!(cfg.is_subscribed(k));
        }

        // No duplicate keys in subscribed_registries.
        let mut unique = cfg.subscribed_registries.clone();
        unique.sort_unstable();
        unique.dedup();
        prop_assert_eq!(unique.len(), cfg.subscribed_registries.len());

        for k in &keys {
            cfg.unsubscribe(k);
            prop_assert!(!cfg.is_subscribed(k));
        }
        prop_assert!(cfg.subscribed_registries.is_empty());

        let hosted = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(hosted.is_subscribed(&curated));

        // Visibility matrix invariants.
        prop_assert!(!pkarr_publishable(None));
        prop_assert!(pkarr_publishable(Some(Visibility::Unlisted)));
        prop_assert!(pkarr_publishable(Some(Visibility::Listed)));

        prop_assert!(!registry_listable(None));
        prop_assert!(!registry_listable(Some(Visibility::Unlisted)));
        prop_assert!(registry_listable(Some(Visibility::Listed)));

        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);
    }

    #[test]
    fn discovery_join_route_for_enforces_relay_required_and_disclosures(
        relay_url in "https://[a-z]{3,12}\\.example",
        relay_required in any::<bool>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        cfg.relay_required = relay_required;

        if relay_required {
            // Relay-required with no relay hint must fail closed.
            prop_assert!(route_for(&cfg, None).is_err());
            let route = match route_for(&cfg, Some(&relay_url)) {
                Ok(r) => r,
                Err(err) => return Err(TestCaseError::fail(format!("route_for relay-only: {err}"))),
            };
            prop_assert_eq!(route.clone(), JoinRoute::RelayOnly { relay: relay_url });
            prop_assert!(!route.opens_direct());
            prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
        } else {
            let direct_none = match route_for(&cfg, None) {
                Ok(r) => r,
                Err(err) => return Err(TestCaseError::fail(format!("route_for direct none: {err}"))),
            };
            prop_assert_eq!(direct_none.clone(), JoinRoute::DirectAllowed { relay: None });
            prop_assert!(direct_none.opens_direct());
            prop_assert_eq!(direct_none.disclosure(), DIRECT_DISCLOSURE);

            let direct_some = match route_for(&cfg, Some(&relay_url)) {
                Ok(r) => r,
                Err(err) => return Err(TestCaseError::fail(format!("route_for direct some: {err}"))),
            };
            prop_assert_eq!(direct_some.clone(), JoinRoute::DirectAllowed { relay: Some(relay_url) });
            prop_assert!(direct_some.opens_direct());
            prop_assert_eq!(direct_some.disclosure(), DIRECT_DISCLOSURE);
        }

        prop_assert!(!FactsState::Absent.is_verified());
        prop_assert_eq!(FactsState::Absent.disclosure(), FACTS_ABSENT_DISCLOSURE);
    }

    #[test]
    fn discovery_resolver_arbitrate_rejects_all_non_announcement_offers_and_formats_layers(
        world_id in prop::array::uniform32(any::<u8>()),
        reg_key in prop::array::uniform32(any::<u8>()),
        reason in "[a-z0-9 _-]{1,24}",
        now in any::<u64>(),
    ) {
        prop_assert_eq!(Layer::Invite.to_string(), "invite link");
        prop_assert_eq!(Layer::Pkarr.to_string(), "pkarr");
        let reg_str = Layer::Registry(reg_key).to_string();
        prop_assert!(reg_str.starts_with("registry "));
        prop_assert_eq!(reg_str.len(), "registry ".len() + 8);

        let offers = vec![
            (Layer::Invite, Offer::Absent),
            (Layer::Pkarr, Offer::Failed(reason.clone())),
            (Layer::Registry(reg_key), Offer::Delisted(reason)),
        ];
        prop_assert!(arbitrate(&world_id, offers, now).is_err());
        prop_assert!(arbitrate(&world_id, Vec::new(), now).is_err());
    }
}
