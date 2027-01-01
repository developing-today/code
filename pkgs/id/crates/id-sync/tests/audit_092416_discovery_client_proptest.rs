//! Property-based tests for `id_sync::discovery_client` (Run 221 audit).
//!
//! Covers:
//! - Constructor defaults: `fresh_self_host() == ClientDiscoveryConfig::default()`
//!   and `hosted_with_curated(key)` single-subscription baseline.
//! - Arbitrary `subscribe` / `unsubscribe` sequences against a deduplicated
//!   insertion-order reference model: duplicate suppression, order preservation,
//!   absent-key unsubscribe no-op, and `is_invite_only` / `subscription_count` /
//!   `is_subscribed` consistency.
//! - Builder independence and idempotence for `with_relay_required` and
//!   `with_facts_required`, plus `allows_direct_connections` /
//!   `direct_connections_allowed` / `relay_disclosure` invariants.
//! - Visibility monotonicity: `registry_listable(v)` implies
//!   `pkarr_publishable(v)` across all `Option<Visibility>` states.
//!
//! Refs #10709, #18843, #15646, #4406.

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

fn registry_key_strategy() -> impl Strategy<Value = [u8; 32]> {
    (0u8..16u8).prop_map(|tag| {
        let mut key = [0u8; 32];
        key[0] = tag;
        key[31] = tag.wrapping_mul(17);
        key
    })
}

fn visibility_opt_strategy() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

#[test]
fn fresh_self_host_and_disclosure_defaults() {
    let cfg = ClientDiscoveryConfig::fresh_self_host();
    assert_eq!(cfg, ClientDiscoveryConfig::default());
    assert!(cfg.is_invite_only());
    assert_eq!(cfg.subscription_count(), 0);
    assert!(cfg.allows_direct_connections());
    assert!(!cfg.relay_required);
    assert!(!cfg.facts_required);
    assert_eq!(cfg.relay_disclosure(), None);
    assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
}

proptest! {
    #[test]
    fn hosted_with_curated_starts_with_single_key(curated in any::<[u8; 32]>()) {
        let cfg = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(!cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 1);
        prop_assert!(cfg.is_subscribed(&curated));
        prop_assert_eq!(cfg.subscribed_registries.as_slice(), &[curated]);
        prop_assert!(!cfg.relay_required);
        prop_assert!(!cfg.facts_required);
        prop_assert!(cfg.allows_direct_connections());
        prop_assert_eq!(cfg.relay_disclosure(), None);
    }

    #[test]
    fn subscribe_unsubscribe_matches_ordered_unique_model(
        ops in prop::collection::vec((any::<bool>(), registry_key_strategy()), 0..=48),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let mut model: Vec<[u8; 32]> = Vec::new();

        for (is_sub, key) in ops {
            if is_sub {
                cfg.subscribe(key);
                if !model.contains(&key) {
                    model.push(key);
                }
            } else {
                cfg.unsubscribe(&key);
                model.retain(|k| k != &key);
            }

            prop_assert_eq!(&cfg.subscribed_registries, &model);
            prop_assert_eq!(cfg.subscription_count(), model.len());
            prop_assert_eq!(cfg.is_invite_only(), model.is_empty());
            prop_assert_eq!(cfg.is_subscribed(&key), model.contains(&key));
        }

        // Duplicate subscribe of every already-present key is a no-op.
        let snapshot = cfg.subscribed_registries.clone();
        for key in &snapshot {
            cfg.subscribe(*key);
        }
        prop_assert_eq!(&cfg.subscribed_registries, &snapshot);
    }

    #[test]
    fn builders_are_independent_idempotent_and_consistent_with_disclosure(
        keys in prop::collection::vec(registry_key_strategy(), 0..=8),
        relay_a in any::<bool>(),
        relay_b in any::<bool>(),
        facts_a in any::<bool>(),
        facts_b in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for k in keys {
            base.subscribe(k);
        }
        let expected_keys = base.subscribed_registries.clone();

        let built = base
            .with_relay_required(relay_a)
            .with_facts_required(facts_a)
            .with_relay_required(relay_b)
            .with_facts_required(facts_b);

        prop_assert_eq!(&built.subscribed_registries, &expected_keys);
        prop_assert_eq!(built.relay_required, relay_b);
        prop_assert_eq!(built.facts_required, facts_b);
        prop_assert_eq!(built.allows_direct_connections(), !relay_b);
        prop_assert_eq!(
            built.allows_direct_connections(),
            direct_connections_allowed(relay_b)
        );
        if relay_b {
            prop_assert_eq!(built.relay_disclosure(), Some(RELAY_REQUIRED_DISCLOSURE));
        } else {
            prop_assert_eq!(built.relay_disclosure(), None);
        }
    }

    #[test]
    fn visibility_monotonicity_holds_for_all_states(vis in visibility_opt_strategy()) {
        let pkarr = pkarr_publishable(vis);
        let listed = registry_listable(vis);

        // Listing in a registry strictly requires pkarr publishability.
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
