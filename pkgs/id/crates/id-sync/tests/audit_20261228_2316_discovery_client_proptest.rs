//! Property-based integration tests for `id_sync::discovery_client` (Crate Audit 1A).
//!
//! Covers `ClientDiscoveryConfig` constructors, ordered-set subscription
//! state-machine invariants, orthogonal builder toggles (`with_relay_required`,
//! `with_facts_required`), honest relay disclosure duality, and the
//! `pkarr_publishable` / `registry_listable` visibility lattice.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
enum Op {
    Subscribe(u8),
    Unsubscribe(u8),
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0u8..12).prop_map(Op::Subscribe),
        (0u8..12).prop_map(Op::Unsubscribe),
    ]
}

fn key_for(tag: u8) -> [u8; 32] {
    let mut k = [0u8; 32];
    k[0] = tag;
    k[31] = tag.wrapping_mul(37);
    k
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

    /// `fresh_self_host` matches `Default` with zero subscriptions, while
    /// `hosted_with_curated` starts with exactly the curated key and permissive
    /// defaults.
    #[test]
    fn constructors_match_documented_defaults(curated in any::<[u8; 32]>(), other in any::<[u8; 32]>()) {
        let fresh = ClientDiscoveryConfig::fresh_self_host();
        prop_assert_eq!(&fresh, &ClientDiscoveryConfig::default());
        prop_assert!(fresh.is_invite_only());
        prop_assert_eq!(fresh.subscription_count(), 0);
        prop_assert!(fresh.allows_direct_connections());
        prop_assert_eq!(fresh.relay_disclosure(), None);
        prop_assert!(!fresh.relay_required);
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

    /// Arbitrary subscribe/unsubscribe operation sequences preserve insertion
    /// order, uniqueness, idempotence, `subscription_count`, and
    /// `is_invite_only` against an ordered-set reference model.
    #[test]
    fn subscribe_unsubscribe_preserves_ordered_set_invariants(
        initial in prop::option::of(0u8..12),
        ops in prop::collection::vec(op_strategy(), 0..=64),
    ) {
        let mut config = match initial {
            Some(tag) => ClientDiscoveryConfig::hosted_with_curated(key_for(tag)),
            None => ClientDiscoveryConfig::fresh_self_host(),
        };
        let mut expected: Vec<[u8; 32]> = match initial {
            Some(tag) => vec![key_for(tag)],
            None => Vec::new(),
        };

        for op in ops {
            match op {
                Op::Subscribe(tag) => {
                    let key = key_for(tag);
                    config.subscribe(key);
                    config.subscribe(key); // idempotent repeat
                    if !expected.contains(&key) {
                        expected.push(key);
                    }
                }
                Op::Unsubscribe(tag) => {
                    let key = key_for(tag);
                    config.unsubscribe(&key);
                    config.unsubscribe(&key); // idempotent repeat
                    expected.retain(|k| k != &key);
                }
            }

            prop_assert_eq!(&config.subscribed_registries, &expected);
            prop_assert_eq!(config.subscription_count(), expected.len());
            prop_assert_eq!(config.is_invite_only(), expected.is_empty());

            // Uniqueness invariant: no duplicate keys ever appear.
            for (i, left) in config.subscribed_registries.iter().enumerate() {
                for right in &config.subscribed_registries[i + 1..] {
                    prop_assert_ne!(left, right);
                }
            }

            for probe in 0u8..12 {
                let key = key_for(probe);
                prop_assert_eq!(config.is_subscribed(&key), expected.contains(&key));
            }
        }
    }

    /// Builder toggles `with_relay_required` and `with_facts_required` are
    /// orthogonal, last-write-wins, and never mutate `subscribed_registries`.
    #[test]
    fn builder_toggles_are_orthogonal_and_preserve_subscriptions(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..8),
        r1 in any::<bool>(),
        f1 in any::<bool>(),
        r2 in any::<bool>(),
        f2 in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for k in keys {
            base.subscribe(k);
        }
        let expected_subs = base.subscribed_registries.clone();

        let updated = base
            .with_relay_required(r1)
            .with_facts_required(f1)
            .with_relay_required(r2)
            .with_facts_required(f2);

        prop_assert_eq!(&updated.subscribed_registries, &expected_subs);
        prop_assert_eq!(updated.relay_required, r2);
        prop_assert_eq!(updated.facts_required, f2);
        prop_assert_eq!(updated.allows_direct_connections(), !r2);
        prop_assert_eq!(
            updated.allows_direct_connections(),
            direct_connections_allowed(r2)
        );
        prop_assert_eq!(
            updated.relay_disclosure(),
            if r2 {
                Some(RELAY_REQUIRED_DISCLOSURE)
            } else {
                None
            }
        );
    }

    /// Visibility lattice: `registry_listable` strictly implies
    /// `pkarr_publishable`; `None` is undiscoverable; `Unlisted` is pkarr-only;
    /// `Listed` is both pkarr-publishable and registry-listable.
    #[test]
    fn visibility_lattice_invariants(vis in visibility_strategy()) {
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

    /// `direct_connections_allowed` is exact boolean negation and matches
    /// `ClientDiscoveryConfig::relay_disclosure` presence.
    #[test]
    fn relay_policy_and_disclosure_duality(relay_required in any::<bool>()) {
        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);
        let cfg = ClientDiscoveryConfig::fresh_self_host().with_relay_required(relay_required);
        prop_assert_eq!(cfg.allows_direct_connections(), !relay_required);
        prop_assert_eq!(cfg.relay_disclosure().is_some(), relay_required);
        if let Some(msg) = cfg.relay_disclosure() {
            prop_assert_eq!(msg, RELAY_REQUIRED_DISCLOSURE);
            prop_assert!(!msg.is_empty());
        }
    }
}
