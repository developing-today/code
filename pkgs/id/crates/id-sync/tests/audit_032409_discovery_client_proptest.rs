//! Property-based tests for [`id_sync::discovery_client`] (Run 215 audit, Refs #10709 #18843).
//!
//! Covers:
//! - Full-entropy `[u8; 32]` registry key subscription/unsubscription order,
//!   uniqueness, idempotence, `is_invite_only()`, and `subscription_count()`;
//! - Builder orthogonality and commutativity (`with_relay_required`,
//!   `with_facts_required`) without mutating registry subscriptions;
//! - Relay-required policy invariants (`allows_direct_connections`,
//!   `direct_connections_allowed`, `relay_disclosure`, `RELAY_REQUIRED_DISCLOSURE`);
//! - Visibility disclosure hierarchy (`registry_listable` implies
//!   `pkarr_publishable`; `None` is undiscoverable; `Unlisted` is pkarr-only);
//! - Defensive cleanup when duplicate keys are pushed directly into the public
//!   `subscribed_registries` vector and then removed via `unsubscribe`.

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

#[derive(Clone, Debug)]
enum RegistryOp {
    Subscribe([u8; 32]),
    Unsubscribe([u8; 32]),
}

fn key_pool_strategy() -> impl Strategy<Value = Vec<[u8; 32]>> {
    prop::collection::vec(any::<[u8; 32]>(), 1..=8)
}

fn visibility_strategy() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// Arbitrary sequences of subscribe/unsubscribe over full 32-byte keys match
    /// an ordered-set reference model and keep `is_invite_only`,
    /// `subscription_count`, and `is_subscribed` consistent at every step.
    #[test]
    fn full_32byte_subscription_lifecycle_matches_ordered_set(
        pool in key_pool_strategy(),
        initial_curated_idx in prop::option::of(0usize..8),
        raw_ops in prop::collection::vec((any::<bool>(), 0usize..8), 0..=40),
    ) {
        let initial = initial_curated_idx.map(|i| pool[i % pool.len()]);
        let mut config = match initial {
            Some(k) => ClientDiscoveryConfig::hosted_with_curated(k),
            None => ClientDiscoveryConfig::fresh_self_host(),
        };
        let mut model: Vec<[u8; 32]> = initial.into_iter().collect();

        prop_assert_eq!(config.is_invite_only(), model.is_empty());
        prop_assert_eq!(config.subscription_count(), model.len());
        prop_assert!(config.allows_direct_connections());
        prop_assert!(!config.facts_required);
        prop_assert_eq!(config.relay_disclosure(), None);

        let ops: Vec<RegistryOp> = raw_ops
            .into_iter()
            .map(|(is_sub, idx)| {
                let key = pool[idx % pool.len()];
                if is_sub {
                    RegistryOp::Subscribe(key)
                } else {
                    RegistryOp::Unsubscribe(key)
                }
            })
            .collect();

        for op in ops {
            match op {
                RegistryOp::Subscribe(key) => {
                    config.subscribe(key);
                    config.subscribe(key); // idempotent
                    if !model.contains(&key) {
                        model.push(key);
                    }
                }
                RegistryOp::Unsubscribe(key) => {
                    config.unsubscribe(&key);
                    config.unsubscribe(&key); // idempotent
                    model.retain(|k| k != &key);
                }
            }
            prop_assert_eq!(&config.subscribed_registries, &model);
            prop_assert_eq!(config.subscription_count(), model.len());
            prop_assert_eq!(config.is_invite_only(), model.is_empty());
            for key in &pool {
                prop_assert_eq!(config.is_subscribed(key), model.contains(key));
            }
        }
    }

    /// `with_relay_required` and `with_facts_required` commute, preserve
    /// `subscribed_registries`, and keep `allows_direct_connections` and
    /// `relay_disclosure` synchronized with `relay_required`.
    #[test]
    fn builder_flags_commute_and_sync_relay_disclosure(
        curated in prop::option::of(any::<[u8; 32]>()),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let base = match curated {
            Some(key) => ClientDiscoveryConfig::hosted_with_curated(key),
            None => ClientDiscoveryConfig::fresh_self_host(),
        };
        let a = base
            .clone()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        let b = base
            .clone()
            .with_facts_required(facts_required)
            .with_relay_required(relay_required);

        prop_assert_eq!(&a, &b);
        prop_assert_eq!(&a.subscribed_registries, &base.subscribed_registries);
        prop_assert_eq!(a.relay_required, relay_required);
        prop_assert_eq!(a.facts_required, facts_required);
        prop_assert_eq!(a.allows_direct_connections(), !relay_required);
        prop_assert_eq!(
            a.allows_direct_connections(),
            direct_connections_allowed(relay_required)
        );
        if relay_required {
            prop_assert_eq!(a.relay_disclosure(), Some(RELAY_REQUIRED_DISCLOSURE));
        } else {
            prop_assert_eq!(a.relay_disclosure(), None);
        }
    }

    /// Even if duplicate keys are pushed directly into the public
    /// `subscribed_registries` vector, `unsubscribe` removes every occurrence.
    #[test]
    fn unsubscribe_cleans_all_direct_duplicates(
        target in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
        copies in 1usize..=6,
    ) {
        prop_assume!(target != other);
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        for _ in 0..copies {
            config.subscribed_registries.push(target);
        }
        config.subscribed_registries.push(other);
        prop_assert!(config.is_subscribed(&target));
        config.unsubscribe(&target);
        prop_assert!(!config.is_subscribed(&target));
        prop_assert!(config.is_subscribed(&other));
        prop_assert_eq!(config.subscription_count(), 1);
    }

    /// Visibility invariants: `registry_listable` implies `pkarr_publishable`,
    /// private (`None`) is undiscoverable, and `Unlisted` is never listable.
    #[test]
    fn visibility_policy_hierarchy_holds(vis in visibility_strategy()) {
        if registry_listable(vis) {
            prop_assert!(pkarr_publishable(vis));
        }
        match vis {
            None => {
                prop_assert!(!pkarr_publishable(vis));
                prop_assert!(!registry_listable(vis));
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(pkarr_publishable(vis));
                prop_assert!(!registry_listable(vis));
            }
            Some(Visibility::Listed) => {
                prop_assert!(pkarr_publishable(vis));
                prop_assert!(registry_listable(vis));
            }
        }
    }
}
