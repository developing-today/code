//! Property-based tests for `id_sync::dht` (`DhtPolicy` normalization,
//! mode-predicate partitioning, set ordering/deduplication, and `with_lookup`
//! builder plumbing).
//!
//! Producer batch `id-sync-xmod-231453-dht-proptest-v1` (Refs #4406).

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use id_sync::dht::{DhtPolicy, with_lookup};
use iroh::{
    Endpoint,
    address_lookup::MemoryLookup,
    endpoint::{RelayMode, presets},
};
use proptest::prelude::*;

fn world_name_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        "[a-zA-Z0-9._:/-]{1,24}",
        ".{0,16}",
    ]
}

fn policy_strategy() -> impl Strategy<Value = DhtPolicy> {
    prop_oneof![
        Just(DhtPolicy::Off),
        Just(DhtPolicy::Server),
        Just(DhtPolicy::Endpoint(BTreeSet::new())),
        prop::collection::btree_set(world_name_strategy(), 1..=12).prop_map(DhtPolicy::Endpoint),
    ]
}

proptest! {
    #[test]
    fn prop_from_worlds_normalizes_deduplicates_and_sorts(
        worlds in prop::collection::vec(world_name_strategy(), 0..=16),
        probe in world_name_strategy(),
    ) {
        let expected: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds);

        if expected.is_empty() {
            prop_assert_eq!(&policy, &DhtPolicy::Off);
            prop_assert!(policy.is_off());
            prop_assert!(!policy.is_on());
            prop_assert!(!policy.is_server_wide());
            prop_assert_eq!(policy.opted_in_count(), 0);
            prop_assert!(policy.opted_in().next().is_none());
            prop_assert!(!policy.has_opted_in_world(&probe));
        } else {
            prop_assert!(policy.is_on());
            prop_assert!(!policy.is_off());
            prop_assert!(!policy.is_server_wide());
            prop_assert_eq!(policy.opted_in_count(), expected.len());

            let listed: Vec<&str> = policy.opted_in().collect();
            let expected_vec: Vec<&str> = expected.iter().map(String::as_str).collect();
            prop_assert_eq!(listed.as_slice(), expected_vec.as_slice());
            prop_assert!(listed.windows(2).all(|pair| pair[0] < pair[1]));

            for world in &expected {
                prop_assert!(policy.has_opted_in_world(world));
            }
            prop_assert_eq!(policy.has_opted_in_world(&probe), expected.contains(&probe));
        }
    }

    #[test]
    fn prop_from_worlds_is_order_and_duplicate_invariant(
        worlds in prop::collection::vec(world_name_strategy(), 0..=16),
    ) {
        let forward = DhtPolicy::from_worlds(worlds.iter().cloned());
        let reversed = DhtPolicy::from_worlds(worlds.iter().rev().cloned());
        let mut duplicated = worlds.clone();
        duplicated.extend(worlds);
        let deduped = DhtPolicy::from_worlds(duplicated);

        prop_assert_eq!(&forward, &reversed);
        prop_assert_eq!(&forward, &deduped);
    }

    #[test]
    fn prop_from_server_and_default_mode_partition(
        enabled in any::<bool>(),
        probe in world_name_strategy(),
    ) {
        prop_assert_eq!(DhtPolicy::default(), DhtPolicy::Off);

        let policy = DhtPolicy::from_server(enabled);
        prop_assert_eq!(policy.is_on(), enabled);
        prop_assert_eq!(policy.is_off(), !enabled);
        prop_assert_eq!(policy.is_server_wide(), enabled);
        prop_assert_eq!(policy.opted_in_count(), 0);
        prop_assert_eq!(policy.opted_in().count(), 0);
        prop_assert!(!policy.has_opted_in_world(&probe));
    }

    #[test]
    fn prop_mode_predicates_and_count_stay_consistent_across_all_variants(
        policy in policy_strategy(),
        probe in world_name_strategy(),
    ) {
        prop_assert_eq!(policy.is_on(), !policy.is_off());
        prop_assert!(!(policy.is_off() && policy.is_server_wide()));
        prop_assert_eq!(policy.opted_in().count(), policy.opted_in_count());
        prop_assert_eq!(&policy.clone(), &policy);

        if policy.is_off() || policy.is_server_wide() {
            prop_assert_eq!(policy.opted_in_count(), 0);
            prop_assert!(!policy.has_opted_in_world(&probe));
        } else {
            let expected_has = policy.opted_in().any(|w| w == probe);
            prop_assert_eq!(policy.has_opted_in_world(&probe), expected_has);
        }
    }

    #[test]
    fn prop_with_lookup_accepts_every_policy_variant_without_panic(
        policy in policy_strategy(),
    ) {
        let builder = Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled);
        let lookup = MemoryLookup::new();
        let configured = with_lookup(&policy, builder, lookup);
        drop(configured);
    }
}
