//! Property-based tests for `id_sync::discovery_client`
//! (Refs #10709, Refs #15646, Refs #18843).
//!
//! Covers builder/default equivalence, ordered-set registry subscription
//! algebra, invite-only and subscription-count consistency, relay-required
//! disclosure and direct-connection negation, facts-required independence,
//! and visibility publishability/listability lattice invariants.

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

fn visibility_opt() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

proptest! {
    #[test]
    fn fresh_self_host_and_hosted_curated_constructors_satisfy_invariants(
        curated in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
    ) {
        let self_host = ClientDiscoveryConfig::fresh_self_host();
        prop_assert_eq!(&self_host, &ClientDiscoveryConfig::default());
        prop_assert!(self_host.is_invite_only());
        prop_assert_eq!(self_host.subscription_count(), 0);
        prop_assert!(!self_host.relay_required);
        prop_assert!(!self_host.facts_required);
        prop_assert!(self_host.allows_direct_connections());
        prop_assert_eq!(self_host.relay_disclosure(), None);

        let hosted = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(!hosted.is_invite_only());
        prop_assert_eq!(hosted.subscription_count(), 1);
        prop_assert!(hosted.is_subscribed(&curated));
        prop_assert_eq!(hosted.is_subscribed(&other), other == curated);
        prop_assert!(hosted.allows_direct_connections());
        prop_assert!(!hosted.facts_required);
        prop_assert_eq!(hosted.relay_disclosure(), None);
    }

    #[test]
    fn subscribe_unsubscribe_preserves_uniqueness_order_and_count_invariants(
        ops in proptest::collection::vec((any::<bool>(), 0u8..16), 0..=64),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let mut expected: Vec<[u8; 32]> = Vec::new();

        for (is_sub, tag) in ops {
            let key = [tag; 32];
            if is_sub {
                cfg.subscribe(key);
                if !expected.contains(&key) {
                    expected.push(key);
                }
            } else {
                cfg.unsubscribe(&key);
                expected.retain(|k| k != &key);
            }

            prop_assert_eq!(&cfg.subscribed_registries, &expected);
            prop_assert_eq!(cfg.subscription_count(), expected.len());
            prop_assert_eq!(cfg.is_invite_only(), expected.is_empty());

            // Verify no duplicate registry keys ever appear.
            for i in 0..cfg.subscribed_registries.len() {
                for j in (i + 1)..cfg.subscribed_registries.len() {
                    prop_assert_ne!(cfg.subscribed_registries[i], cfg.subscribed_registries[j]);
                }
            }
        }
    }

    #[test]
    fn relay_and_facts_builders_are_independent_and_match_disclosure_policy(
        curated in any::<[u8; 32]>(),
        relay1 in any::<bool>(),
        relay2 in any::<bool>(),
        facts1 in any::<bool>(),
        facts2 in any::<bool>(),
    ) {
        let cfg = ClientDiscoveryConfig::hosted_with_curated(curated)
            .with_relay_required(relay1)
            .with_facts_required(facts1)
            .with_relay_required(relay2)
            .with_facts_required(facts2);

        prop_assert_eq!(cfg.relay_required, relay2);
        prop_assert_eq!(cfg.facts_required, facts2);
        prop_assert_eq!(cfg.allows_direct_connections(), !relay2);
        prop_assert_eq!(
            cfg.allows_direct_connections(),
            direct_connections_allowed(relay2)
        );

        let expected_disclosure = if relay2 {
            Some(RELAY_REQUIRED_DISCLOSURE)
        } else {
            None
        };
        prop_assert_eq!(cfg.relay_disclosure(), expected_disclosure);
        prop_assert!(cfg.is_subscribed(&curated));
        prop_assert_eq!(cfg.subscription_count(), 1);
    }

    #[test]
    fn visibility_policy_implies_listable_subset_of_pkarr_publishable(
        vis in visibility_opt(),
    ) {
        let pkarr = pkarr_publishable(vis);
        let listed = registry_listable(vis);

        if listed {
            prop_assert!(pkarr);
        }
        match vis {
            None => {
                prop_assert!(!pkarr);
                prop_assert!(!listed);
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(pkarr);
                prop_assert!(!listed);
            }
            Some(Visibility::Listed) => {
                prop_assert!(pkarr);
                prop_assert!(listed);
            }
        }
    }
}
