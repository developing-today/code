#![forbid(unsafe_code)]
//! Integration property-based tests for `id_sync::discovery_client`
//! (run `131349`, visibility lattice implications, relay disclosure
//! complementarity, builder last-write-wins idempotency, re-subscribe
//! tail-ordering, and clone/eq/debug invariants).

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, pkarr_publishable, registry_listable,
};
use proptest::collection::vec;
use proptest::prelude::*;

fn arb_visibility() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

fn tag_key(tag: u8) -> [u8; 32] {
    [tag; 32]
}

proptest! {
    #[test]
    fn visibility_lattice_implication_and_private_isolation(
        vis in arb_visibility(),
    ) {
        let pkarr = pkarr_publishable(vis);
        let listed = registry_listable(vis);

        // Listing in a registry strictly requires pkarr publishability.
        prop_assert!(!listed || pkarr);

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

    #[test]
    fn relay_disclosure_and_allows_direct_are_exact_complements(
        tags in vec(0_u8..16_u8, 0..12),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        for tag in tags {
            cfg.subscribe(tag_key(tag));
        }

        let disclosure = cfg.relay_disclosure();
        prop_assert_eq!(disclosure.is_some(), !cfg.allows_direct_connections());
        prop_assert_eq!(disclosure.is_some(), relay_required);

        if let Some(text) = disclosure {
            prop_assert_eq!(text, RELAY_REQUIRED_DISCLOSURE);
            prop_assert!(text.to_ascii_lowercase().contains("relay"));
            prop_assert!(text.contains("IP"));
        }
    }

    #[test]
    fn builder_setters_are_idempotent_and_last_write_wins(
        tags in vec(0_u8..16_u8, 0..8),
        first_relay in any::<bool>(),
        second_relay in any::<bool>(),
        first_facts in any::<bool>(),
        second_facts in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for tag in tags {
            base.subscribe(tag_key(tag));
        }
        let expected_regs = base.subscribed_registries.clone();

        let chained = base
            .clone()
            .with_relay_required(first_relay)
            .with_relay_required(second_relay)
            .with_facts_required(first_facts)
            .with_facts_required(second_facts);
        let direct = base
            .with_relay_required(second_relay)
            .with_facts_required(second_facts);

        prop_assert_eq!(&chained, &direct);
        prop_assert_eq!(chained.subscribed_registries.as_slice(), expected_regs.as_slice());
        prop_assert_eq!(chained.relay_required, second_relay);
        prop_assert_eq!(chained.facts_required, second_facts);
    }

    #[test]
    fn subscribe_is_order_preserving_and_resubscribe_moves_removed_key_to_tail(
        raw_tags in vec(0_u8..32_u8, 2..16),
        pick in any::<usize>(),
    ) {
        let mut unique: Vec<u8> = Vec::new();
        for t in raw_tags {
            if !unique.contains(&t) {
                unique.push(t);
            }
        }
        prop_assume!(unique.len() >= 2);

        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for &t in &unique {
            cfg.subscribe(tag_key(t));
        }

        let target_tag = unique[pick % unique.len()];
        let target_key = tag_key(target_tag);
        cfg.unsubscribe(&target_key);
        prop_assert!(!cfg.is_subscribed(&target_key));
        prop_assert_eq!(cfg.subscription_count(), unique.len() - 1);

        cfg.subscribe(target_key);
        let mut expected: Vec<[u8; 32]> = unique
            .iter()
            .copied()
            .filter(|&t| t != target_tag)
            .map(tag_key)
            .collect();
        expected.push(target_key);

        prop_assert_eq!(cfg.subscribed_registries.as_slice(), expected.as_slice());
        prop_assert_eq!(cfg.subscribed_registries.last(), Some(&target_key));
    }

    #[test]
    fn config_clone_equality_and_debug_format_invariants(
        tags in vec(0_u8..20_u8, 0..10),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        for tag in tags {
            cfg.subscribe(tag_key(tag));
        }

        let cloned = cfg.clone();
        prop_assert_eq!(&cfg, &cloned);

        let flipped_relay = cfg.clone().with_relay_required(!relay_required);
        prop_assert_ne!(&cfg, &flipped_relay);

        let flipped_facts = cfg.clone().with_facts_required(!facts_required);
        prop_assert_ne!(&cfg, &flipped_facts);

        let mut with_extra = cfg.clone();
        with_extra.subscribe(tag_key(255));
        prop_assert_ne!(&cfg, &with_extra);

        let dbg_text = format!("{cfg:?}");
        prop_assert!(dbg_text.contains("ClientDiscoveryConfig"));
        prop_assert!(dbg_text.contains("relay_required"));
        prop_assert!(dbg_text.contains("facts_required"));
    }
}
