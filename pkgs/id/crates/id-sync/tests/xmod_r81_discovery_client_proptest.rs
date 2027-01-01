//! ABI.md boundary audit (Run 249, `2027-01-01T14:23:10Z` / `2027-01-01T08:23:10-0600`).
//!
//! This Rust property-based test exercises `id_sync::discovery_client` purely on
//! the native host side and does not expose or invoke any Wasm32 guest exports
//! (`plaza_*` in `pkgs/id/examples/roc-world/ABI.md` or `web_*` in
//! `pkgs/id/examples/roc-web-wasm/ABI.md`), nor the 3-callback native stdio ABI
//! (`roc_init`, `roc_update`, `roc_view` in `pkgs/id/examples/roc-stdio/platform.roc`).
//!
//! Audit result: no ABI signature, layout, ownership, or error-code drift found.

//! Integration property-based tests for [`id_sync::discovery_client`].
//!
//! Audited slice: `pkgs/id/crates/id-sync/src/discovery_client.rs` (Run 81, `#14`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
enum SubOp {
    Subscribe([u8; 32]),
    Unsubscribe([u8; 32]),
}

fn key_from_tag(tag: u8) -> [u8; 32] {
    let mut key = [0_u8; 32];
    for (idx, slot) in key.iter_mut().enumerate() {
        *slot = tag.wrapping_add(u8::try_from(idx).unwrap_or(0));
    }
    key
}

fn sub_op_strategy() -> impl Strategy<Value = SubOp> {
    prop_oneof![
        (0_u8..16).prop_map(|tag| SubOp::Subscribe(key_from_tag(tag))),
        (0_u8..16).prop_map(|tag| SubOp::Unsubscribe(key_from_tag(tag))),
    ]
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

    /// Builder methods (`with_relay_required`, `with_facts_required`) commute,
    /// leave registry subscriptions untouched, and keep all query helpers
    /// (`allows_direct_connections`, `relay_disclosure`, `is_invite_only`,
    /// `subscription_count`) mutually consistent.
    #[test]
    fn builders_and_policy_queries_stay_consistent(
        initial_curated in prop::option::of(0_u8..16),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let base = match initial_curated {
            Some(tag) => ClientDiscoveryConfig::hosted_with_curated(key_from_tag(tag)),
            None => ClientDiscoveryConfig::fresh_self_host(),
        };

        let ab = base
            .clone()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        let ba = base
            .clone()
            .with_facts_required(facts_required)
            .with_relay_required(relay_required);

        prop_assert_eq!(&ab, &ba);
        prop_assert_eq!(&ab.subscribed_registries, &base.subscribed_registries);
        prop_assert_eq!(ab.relay_required, relay_required);
        prop_assert_eq!(ab.facts_required, facts_required);
        prop_assert_eq!(ab.allows_direct_connections(), direct_connections_allowed(relay_required));
        prop_assert_eq!(ab.allows_direct_connections(), !relay_required);
        prop_assert_eq!(
            ab.relay_disclosure(),
            if relay_required {
                Some(RELAY_REQUIRED_DISCLOSURE)
            } else {
                None
            }
        );
        prop_assert_eq!(ab.is_invite_only(), initial_curated.is_none());
        prop_assert_eq!(ab.subscription_count(), usize::from(initial_curated.is_some()));
    }

    /// Arbitrary subscribe/unsubscribe sequences preserve insertion order,
    /// uniqueness, idempotence, `subscription_count`, and `is_invite_only`
    /// against an ordered-set reference model.
    #[test]
    fn subscribe_unsubscribe_matches_ordered_set_and_count_invariants(
        initial_curated in prop::option::of(0_u8..16),
        ops in prop::collection::vec(sub_op_strategy(), 0..=48),
    ) {
        let mut config = match initial_curated {
            Some(tag) => ClientDiscoveryConfig::hosted_with_curated(key_from_tag(tag)),
            None => ClientDiscoveryConfig::fresh_self_host(),
        };
        let mut model: Vec<[u8; 32]> = match initial_curated {
            Some(tag) => vec![key_from_tag(tag)],
            None => Vec::new(),
        };

        for op in ops {
            match op {
                SubOp::Subscribe(key) => {
                    config.subscribe(key);
                    config.subscribe(key);
                    if !model.contains(&key) {
                        model.push(key);
                    }
                }
                SubOp::Unsubscribe(key) => {
                    config.unsubscribe(&key);
                    config.unsubscribe(&key);
                    model.retain(|existing| existing != &key);
                }
            }

            prop_assert_eq!(&config.subscribed_registries, &model);
            prop_assert_eq!(config.subscription_count(), model.len());
            prop_assert_eq!(config.is_invite_only(), model.is_empty());
            for probe_tag in 0_u8..16 {
                let probe = key_from_tag(probe_tag);
                prop_assert_eq!(config.is_subscribed(&probe), model.contains(&probe));
            }
        }
    }

    /// Unsubscribing the sole curated registry returns a hosted config to
    /// exact equality with `fresh_self_host()` / `Default::default()`.
    #[test]
    fn unsubscribing_curated_key_returns_to_fresh_self_host(curated in any::<[u8; 32]>()) {
        let mut config = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(!config.is_invite_only());
        prop_assert_eq!(config.subscription_count(), 1);
        prop_assert!(config.is_subscribed(&curated));

        config.unsubscribe(&curated);
        prop_assert!(config.is_invite_only());
        prop_assert_eq!(config.subscription_count(), 0);
        prop_assert!(!config.is_subscribed(&curated));
        prop_assert_eq!(&config, &ClientDiscoveryConfig::fresh_self_host());
        prop_assert_eq!(&config, &ClientDiscoveryConfig::default());
    }

    /// Visibility gate monotonicity: `registry_listable` strictly implies
    /// `pkarr_publishable`, private (`None`) is undiscoverable at both layers,
    /// and `Unlisted` publishes to pkarr only.
    #[test]
    fn visibility_gate_monotonicity(vis in visibility_strategy()) {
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
