//! Property-based tests for `id_sync::discovery_client` builder commutativity,
//! policy matrix invariants, curated-vs-self-host equivalence, and visibility
//! monotonicity (`Refs #10709`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

fn arb_visibility() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

#[test]
fn relay_required_disclosure_is_non_empty_and_mentions_relay_and_ip() {
    assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
    assert!(RELAY_REQUIRED_DISCLOSURE.contains("relay"));
    assert!(RELAY_REQUIRED_DISCLOSURE.contains("IP"));
}

proptest! {
    #[test]
    fn builder_methods_commute_are_idempotent_and_preserve_subscriptions(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..16),
        relay in any::<bool>(),
        facts in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for key in &keys {
            base.subscribe(*key);
        }
        let expected_regs = base.subscribed_registries.clone();

        let rf = base
            .clone()
            .with_relay_required(relay)
            .with_facts_required(facts);
        let fr = base
            .clone()
            .with_facts_required(facts)
            .with_relay_required(relay);
        let idem = rf
            .clone()
            .with_relay_required(relay)
            .with_facts_required(facts);

        prop_assert_eq!(&rf, &fr);
        prop_assert_eq!(&rf, &idem);
        prop_assert_eq!(&rf.subscribed_registries, &expected_regs);
        prop_assert_eq!(rf.subscription_count(), expected_regs.len());
        prop_assert_eq!(rf.is_invite_only(), expected_regs.is_empty());
        prop_assert_eq!(rf.relay_required, relay);
        prop_assert_eq!(rf.facts_required, facts);
        prop_assert_eq!(
            rf.allows_direct_connections(),
            direct_connections_allowed(relay)
        );
        prop_assert_eq!(
            rf.relay_disclosure(),
            if relay {
                Some(RELAY_REQUIRED_DISCLOSURE)
            } else {
                None
            }
        );
    }

    #[test]
    fn hosted_with_curated_matches_fresh_self_host_plus_subscribe_and_unsubscribes_cleanly(
        curated in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
    ) {
        let hosted = ClientDiscoveryConfig::hosted_with_curated(curated);
        let mut manual = ClientDiscoveryConfig::fresh_self_host();
        manual.subscribe(curated);

        prop_assert_eq!(&hosted, &manual);
        prop_assert!(!hosted.is_invite_only());
        prop_assert_eq!(hosted.subscription_count(), 1);
        prop_assert!(hosted.is_subscribed(&curated));
        prop_assert_eq!(hosted.is_subscribed(&other), other == curated);

        let mut cleared = hosted;
        cleared.unsubscribe(&curated);
        prop_assert!(cleared.is_invite_only());
        prop_assert_eq!(cleared.subscription_count(), 0);
        prop_assert!(!cleared.is_subscribed(&curated));
        prop_assert_eq!(cleared, ClientDiscoveryConfig::default());
    }

    #[test]
    fn visibility_policy_is_monotone_and_private_is_strictly_undiscoverable(
        vis in arb_visibility(),
    ) {
        let pkarr = pkarr_publishable(vis);
        let registry = registry_listable(vis);

        // Monotonicity: any registry-listable world must also be pkarr-publishable.
        prop_assert!(!registry || pkarr);

        match vis {
            None => {
                prop_assert!(!pkarr);
                prop_assert!(!registry);
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(pkarr);
                prop_assert!(!registry);
            }
            Some(Visibility::Listed) => {
                prop_assert!(pkarr);
                prop_assert!(registry);
            }
        }
    }
}
