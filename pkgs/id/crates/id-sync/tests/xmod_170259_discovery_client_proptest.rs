#![forbid(unsafe_code)]
//! Integration property-based tests for `id_sync::discovery_client`
//! (run `170259`: 256-bit single-bit-flip key sensitivity, stateful
//! subscribe/unsubscribe ordered-set oracle, atomic duplicate purging,
//! builder commutativity + relay disclosure bijection, and visibility
//! lattice + constructor parity; Refs #10709, #15646, #18843).

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

fn arb_visibility_opt() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

fn key_from_id(id: u8) -> [u8; 32] {
    let mut key = [0_u8; 32];
    for (idx, slot) in key.iter_mut().enumerate() {
        let idx_byte = u8::try_from(idx).unwrap_or(0);
        *slot = id.wrapping_mul(31).wrapping_add(idx_byte);
    }
    key
}

#[derive(Clone, Debug)]
enum SubOp {
    Subscribe(u8),
    Unsubscribe(u8),
}

fn arb_sub_op() -> impl Strategy<Value = SubOp> {
    prop_oneof![
        (0_u8..12_u8).prop_map(SubOp::Subscribe),
        (0_u8..12_u8).prop_map(SubOp::Unsubscribe),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    #[test]
    fn single_bit_flip_32byte_registry_keys_never_collide_on_subscribe_or_unsubscribe(
        key in any::<[u8; 32]>(),
        byte_idx in 0_usize..32_usize,
        bit_idx in 0_u8..8_u8,
    ) {
        let mut flipped = key;
        if let Some(slot) = flipped.get_mut(byte_idx) {
            *slot ^= 1_u8 << bit_idx;
        }
        prop_assert_ne!(key, flipped);

        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        cfg.subscribe(key);
        cfg.subscribe(flipped);

        prop_assert_eq!(cfg.subscription_count(), 2);
        prop_assert!(!cfg.is_invite_only());
        prop_assert!(cfg.is_subscribed(&key));
        prop_assert!(cfg.is_subscribed(&flipped));
        prop_assert_eq!(cfg.subscribed_registries.as_slice(), &[key, flipped]);

        cfg.unsubscribe(&key);
        prop_assert_eq!(cfg.subscription_count(), 1);
        prop_assert!(!cfg.is_subscribed(&key));
        prop_assert!(cfg.is_subscribed(&flipped));
        prop_assert_eq!(cfg.subscribed_registries.as_slice(), &[flipped]);
    }

    #[test]
    fn stateful_interleaved_subscribe_unsubscribe_matches_ordered_set_oracle(
        ops in prop::collection::vec(arb_sub_op(), 0..64),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let mut oracle: Vec<[u8; 32]> = Vec::new();

        for op in ops {
            match op {
                SubOp::Subscribe(id) => {
                    let key = key_from_id(id);
                    cfg.subscribe(key);
                    if !oracle.contains(&key) {
                        oracle.push(key);
                    }
                }
                SubOp::Unsubscribe(id) => {
                    let key = key_from_id(id);
                    cfg.unsubscribe(&key);
                    oracle.retain(|k| k != &key);
                }
            }

            prop_assert_eq!(&cfg.subscribed_registries, &oracle);
            prop_assert_eq!(cfg.subscription_count(), oracle.len());
            prop_assert_eq!(cfg.is_invite_only(), oracle.is_empty());
            for probe in 0_u8..12_u8 {
                let probe_key = key_from_id(probe);
                prop_assert_eq!(cfg.is_subscribed(&probe_key), oracle.contains(&probe_key));
            }
        }
    }

    #[test]
    fn direct_field_duplicates_are_purged_atomically_by_unsubscribe_preserving_other_order(
        target_id in 0_u8..16_u8,
        raw_ids in prop::collection::vec(0_u8..16_u8, 0..40),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let target = key_from_id(target_id);
        let initial_keys: Vec<[u8; 32]> = raw_ids.iter().copied().map(key_from_id).collect();
        let expected_remaining: Vec<[u8; 32]> = initial_keys
            .iter()
            .copied()
            .filter(|k| k != &target)
            .collect();

        let mut cfg = ClientDiscoveryConfig {
            subscribed_registries: initial_keys,
            relay_required,
            facts_required,
        };
        cfg.unsubscribe(&target);

        prop_assert!(!cfg.is_subscribed(&target));
        prop_assert_eq!(&cfg.subscribed_registries, &expected_remaining);
        prop_assert_eq!(cfg.subscription_count(), expected_remaining.len());
        prop_assert_eq!(cfg.is_invite_only(), expected_remaining.is_empty());
        prop_assert_eq!(cfg.relay_required, relay_required);
        prop_assert_eq!(cfg.facts_required, facts_required);
    }

    #[test]
    fn builders_commute_are_pure_and_couple_relay_disclosure_bijectively(
        initial_ids in prop::collection::vec(0_u8..12_u8, 0..10),
        init_relay in any::<bool>(),
        init_facts in any::<bool>(),
        next_relay in any::<bool>(),
        next_facts in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(init_relay)
            .with_facts_required(init_facts);
        for id in initial_ids {
            base.subscribe(key_from_id(id));
        }

        let order_rf = base
            .clone()
            .with_relay_required(next_relay)
            .with_facts_required(next_facts);
        let order_fr = base
            .clone()
            .with_facts_required(next_facts)
            .with_relay_required(next_relay);

        prop_assert_eq!(&order_rf, &order_fr);
        prop_assert_eq!(&order_rf.subscribed_registries, &base.subscribed_registries);
        prop_assert_eq!(order_rf.relay_required, next_relay);
        prop_assert_eq!(order_rf.facts_required, next_facts);
        prop_assert_eq!(
            order_rf.allows_direct_connections(),
            direct_connections_allowed(next_relay)
        );
        prop_assert_eq!(order_rf.allows_direct_connections(), !next_relay);

        let expected_disclosure = if next_relay {
            Some(RELAY_REQUIRED_DISCLOSURE)
        } else {
            None
        };
        prop_assert_eq!(order_rf.relay_disclosure(), expected_disclosure);
        prop_assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
        prop_assert!(RELAY_REQUIRED_DISCLOSURE.contains("relay"));
        prop_assert!(RELAY_REQUIRED_DISCLOSURE.contains("IP"));
    }

    #[test]
    fn visibility_lattice_and_hosted_vs_self_host_constructors(
        vis in arb_visibility_opt(),
        curated in any::<[u8; 32]>(),
    ) {
        let pub_pkarr = pkarr_publishable(vis);
        let list_reg = registry_listable(vis);

        // Registry listability strictly implies pkarr publishability.
        prop_assert!(!list_reg || pub_pkarr);

        match vis {
            None => {
                prop_assert!(!pub_pkarr);
                prop_assert!(!list_reg);
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(pub_pkarr);
                prop_assert!(!list_reg);
            }
            Some(Visibility::Listed) => {
                prop_assert!(pub_pkarr);
                prop_assert!(list_reg);
            }
        }

        let mut hosted = ClientDiscoveryConfig::hosted_with_curated(curated);
        let mut self_host = ClientDiscoveryConfig::fresh_self_host();
        prop_assert_eq!(&self_host, &ClientDiscoveryConfig::default());
        prop_assert!(self_host.is_invite_only());
        prop_assert_eq!(self_host.subscription_count(), 0);
        prop_assert!(self_host.allows_direct_connections());
        prop_assert!(!self_host.facts_required);

        self_host.subscribe(curated);
        prop_assert_eq!(&hosted, &self_host);
        prop_assert!(!hosted.is_invite_only());
        prop_assert_eq!(hosted.subscription_count(), 1);
        prop_assert!(hosted.is_subscribed(&curated));

        hosted.unsubscribe(&curated);
        prop_assert_eq!(hosted, ClientDiscoveryConfig::default());
    }
}
