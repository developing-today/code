//! Property-based tests auditing `id_sync::discovery_client`
//! (`ClientDiscoveryConfig`, subscription state-machine ordering and
//! deduplication, duplicate-entry cleanup, builder commutativity,
//! `RELAY_REQUIRED_DISCLOSURE`, and `Visibility` monotonicity).
//!
//! Producer telemetry:
//! - Executing model: `Gemini` (generic runtime name)
//! - Timestamp: `2026-12-31T22:27:23Z` UTC / `2026-12-31T16:27:23-06:00` (`America/Chicago`)
//! - Seed: `abb144875ef444f9` (Rank `#14`)
//! - Refs: `#10709`, `#15646`, `#18843`, `#4406`

use std::collections::HashSet;

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

const KEY_POOL_LEN: u8 = 8;

fn key_from_tag(tag: u8) -> [u8; 32] {
    [tag; 32]
}

#[derive(Clone, Debug)]
enum SubOp {
    Subscribe(u8),
    Unsubscribe(u8),
}

fn sub_op_strategy() -> impl Strategy<Value = SubOp> {
    prop_oneof![
        (0u8..KEY_POOL_LEN).prop_map(SubOp::Subscribe),
        (0u8..KEY_POOL_LEN).prop_map(SubOp::Unsubscribe),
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
    #[test]
    fn subscription_state_machine_preserves_order_dedup_and_count_invariants(
        ops in prop::collection::vec(sub_op_strategy(), 1..=32),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        let mut model: Vec<[u8; 32]> = Vec::new();

        for op in ops {
            match op {
                SubOp::Subscribe(tag) => {
                    let key = key_from_tag(tag);
                    config.subscribe(key);
                    if !model.contains(&key) {
                        model.push(key);
                    }
                }
                SubOp::Unsubscribe(tag) => {
                    let key = key_from_tag(tag);
                    config.unsubscribe(&key);
                    model.retain(|k| k != &key);
                }
            }

            prop_assert_eq!(&config.subscribed_registries, &model);
            prop_assert_eq!(config.subscription_count(), model.len());
            prop_assert_eq!(config.is_invite_only(), model.is_empty());

            // Verify uniqueness invariant across the entire subscription list.
            let unique: HashSet<[u8; 32]> = config.subscribed_registries.iter().copied().collect();
            prop_assert_eq!(unique.len(), config.subscription_count());

            for tag in 0u8..KEY_POOL_LEN {
                let key = key_from_tag(tag);
                prop_assert_eq!(config.is_subscribed(&key), model.contains(&key));
            }
        }
    }

    #[test]
    fn unsubscribe_removes_all_directly_injected_duplicate_entries(
        raw_tags in prop::collection::vec(0u8..KEY_POOL_LEN, 0..=24),
        target_tag in 0u8..KEY_POOL_LEN,
    ) {
        let target = key_from_tag(target_tag);
        let initial: Vec<[u8; 32]> = raw_tags.iter().copied().map(key_from_tag).collect();
        let expected_after: Vec<[u8; 32]> = initial
            .iter()
            .copied()
            .filter(|k| k != &target)
            .collect();

        let mut config = ClientDiscoveryConfig {
            subscribed_registries: initial,
            relay_required: false,
            facts_required: false,
        };
        config.unsubscribe(&target);

        prop_assert_eq!(&config.subscribed_registries, &expected_after);
        prop_assert!(!config.is_subscribed(&target));
        prop_assert_eq!(config.subscription_count(), expected_after.len());
        prop_assert_eq!(config.is_invite_only(), expected_after.is_empty());
    }

    #[test]
    fn builder_flags_commute_and_match_direct_connection_and_disclosure_contracts(
        curated_key in any::<[u8; 32]>(),
        use_hosted in any::<bool>(),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let base = if use_hosted {
            ClientDiscoveryConfig::hosted_with_curated(curated_key)
        } else {
            ClientDiscoveryConfig::fresh_self_host()
        };

        let order_a = base
            .clone()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        let order_b = base
            .clone()
            .with_facts_required(facts_required)
            .with_relay_required(relay_required);

        prop_assert_eq!(&order_a, &order_b);
        prop_assert_eq!(&order_a.subscribed_registries, &base.subscribed_registries);
        prop_assert_eq!(order_a.relay_required, relay_required);
        prop_assert_eq!(order_a.facts_required, facts_required);
        prop_assert_eq!(
            order_a.allows_direct_connections(),
            direct_connections_allowed(relay_required)
        );
        prop_assert_eq!(order_a.allows_direct_connections(), !relay_required);

        if relay_required {
            prop_assert_eq!(order_a.relay_disclosure(), Some(RELAY_REQUIRED_DISCLOSURE));
        } else {
            prop_assert_eq!(order_a.relay_disclosure(), None);
        }
        let order_a_debug = format!("{order_a:?}");
        prop_assert!(!order_a_debug.is_empty());
    }

    #[test]
    fn visibility_monotonicity_and_private_undiscoverability(
        vis in visibility_strategy(),
    ) {
        let pkarr = pkarr_publishable(vis);
        let listed = registry_listable(vis);

        // Monotonicity: every registry-listable world must also be pkarr-publishable.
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

#[test]
fn constructors_and_disclosure_text_boundaries() {
    let self_host = ClientDiscoveryConfig::fresh_self_host();
    assert_eq!(self_host, ClientDiscoveryConfig::default());
    assert!(self_host.is_invite_only());
    assert_eq!(self_host.subscription_count(), 0);
    assert!(self_host.allows_direct_connections());
    assert!(!self_host.facts_required);
    assert_eq!(self_host.relay_disclosure(), None);

    let curated = [0x42_u8; 32];
    let hosted = ClientDiscoveryConfig::hosted_with_curated(curated);
    assert!(!hosted.is_invite_only());
    assert_eq!(hosted.subscription_count(), 1);
    assert!(hosted.is_subscribed(&curated));
    assert!(hosted.allows_direct_connections());
    assert!(!hosted.facts_required);
    assert_eq!(hosted.relay_disclosure(), None);

    assert!(RELAY_REQUIRED_DISCLOSURE.contains("relay"));
    assert!(RELAY_REQUIRED_DISCLOSURE.contains("IP"));
}
