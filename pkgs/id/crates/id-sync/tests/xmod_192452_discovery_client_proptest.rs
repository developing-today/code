#![forbid(unsafe_code)]
//! Integration property-based tests for `id_sync::discovery_client` composed
//! with `id_sync::discovery_join` (run `192452`: fail-closed relay-required
//! routing, direct-allowed disclosure parity, subscription/facts orthogonality,
//! resubscribe tail-ordering, and visibility + `FactsState::Absent` invariants;
//! Refs #10709, #15646, #18843).

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FactsState, JoinRoute, route_for,
};
use proptest::prelude::*;

fn arb_visibility_opt() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

fn arb_relay_url() -> impl Strategy<Value = String> {
    "https://relay-[a-z0-9]{1,12}\\.example\\.net"
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    #[test]
    fn route_for_relay_required_enforces_relay_only_and_fails_closed_without_relay(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..6),
        facts_required in any::<bool>(),
        relay_url in arb_relay_url(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(true)
            .with_facts_required(facts_required);
        for k in keys {
            cfg.subscribe(k);
        }

        prop_assert!(!cfg.allows_direct_connections());
        prop_assert!(!direct_connections_allowed(cfg.relay_required));
        prop_assert_eq!(cfg.relay_disclosure(), Some(RELAY_REQUIRED_DISCLOSURE));

        let route = route_for(&cfg, Some(relay_url.as_str()))
            .map_err(|err| TestCaseError::fail(format!("relay_required with relay failed: {err}")))?;
        prop_assert_eq!(&route, &JoinRoute::RelayOnly { relay: relay_url });
        prop_assert!(!route.opens_direct());
        prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
        prop_assert_eq!(cfg.relay_disclosure(), Some(route.disclosure()));

        // Without a published relay, relay-required mode must fail closed.
        let missing = route_for(&cfg, None);
        prop_assert!(missing.is_err());
    }

    #[test]
    fn route_for_direct_allowed_preserves_optional_relay_and_honest_disclosure(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..6),
        facts_required in any::<bool>(),
        relay in prop::option::of(arb_relay_url()),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(false)
            .with_facts_required(facts_required);
        for k in keys {
            cfg.subscribe(k);
        }

        prop_assert!(cfg.allows_direct_connections());
        prop_assert!(direct_connections_allowed(cfg.relay_required));
        prop_assert_eq!(cfg.relay_disclosure(), None);

        let route = route_for(&cfg, relay.as_deref())
            .map_err(|err| TestCaseError::fail(format!("direct_allowed route_for failed: {err}")))?;
        prop_assert_eq!(&route, &JoinRoute::DirectAllowed { relay });
        prop_assert!(route.opens_direct());
        prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
        prop_assert_ne!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
    }

    #[test]
    fn route_for_is_invariant_to_subscriptions_and_facts_required(
        keys_a in prop::collection::vec(any::<[u8; 32]>(), 0..6),
        keys_b in prop::collection::vec(any::<[u8; 32]>(), 0..6),
        facts_a in any::<bool>(),
        facts_b in any::<bool>(),
        relay_required in any::<bool>(),
        relay in prop::option::of(arb_relay_url()),
    ) {
        let mut cfg_a = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(relay_required)
            .with_facts_required(facts_a);
        for k in keys_a {
            cfg_a.subscribe(k);
        }

        let mut cfg_b = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(relay_required)
            .with_facts_required(facts_b);
        for k in keys_b {
            cfg_b.subscribe(k);
        }

        let res_a = route_for(&cfg_a, relay.as_deref());
        let res_b = route_for(&cfg_b, relay.as_deref());

        match (res_a, res_b) {
            (Ok(ra), Ok(rb)) => prop_assert_eq!(ra, rb),
            (Err(_), Err(_)) => prop_assert!(relay_required && relay.is_none()),
            _ => {
                return Err(TestCaseError::fail(
                    "route_for diverged across configs with identical relay_required",
                ));
            }
        }
    }

    #[test]
    fn subscriptions_and_unsubscribe_preserve_canonical_order_across_resubscribe(
        a in any::<[u8; 32]>(),
        b in any::<[u8; 32]>(),
        c in any::<[u8; 32]>(),
    ) {
        prop_assume!(a != b && b != c && a != c);

        let mut cfg = ClientDiscoveryConfig::hosted_with_curated(a);
        cfg.subscribe(b);
        cfg.subscribe(c);
        prop_assert_eq!(cfg.subscribed_registries.as_slice(), &[a, b, c]);

        // Re-subscribing an existing head key preserves original order.
        cfg.subscribe(a);
        prop_assert_eq!(cfg.subscribed_registries.as_slice(), &[a, b, c]);

        // Unsubscribing middle key then re-subscribing moves it to the tail.
        cfg.unsubscribe(&b);
        prop_assert_eq!(cfg.subscribed_registries.as_slice(), &[a, c]);
        prop_assert!(!cfg.is_subscribed(&b));

        cfg.subscribe(b);
        prop_assert_eq!(cfg.subscribed_registries.as_slice(), &[a, c, b]);
        prop_assert_eq!(cfg.subscription_count(), 3);
    }

    #[test]
    fn visibility_gates_and_facts_absent_disclosure_invariants(
        vis in arb_visibility_opt(),
    ) {
        let publishable = pkarr_publishable(vis);
        let listable = registry_listable(vis);
        prop_assert!(!listable || publishable);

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

        let absent = FactsState::Absent;
        prop_assert!(!absent.is_verified());
        prop_assert_eq!(absent.disclosure(), FACTS_ABSENT_DISCLOSURE);
        prop_assert_ne!(absent.disclosure(), RELAY_REQUIRED_DISCLOSURE);
        prop_assert_ne!(absent.disclosure(), DIRECT_DISCLOSURE);
    }
}
