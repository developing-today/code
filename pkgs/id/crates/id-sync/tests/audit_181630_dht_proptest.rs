//! Property-based tests for `id_sync::dht`.
//!
//! Covers `DhtPolicy::{Off, Server, Endpoint}` constructors (`from_server`,
//! `from_worlds`, `Default`), empty-set normalization to `Off`,
//! deduplication and sorted `opted_in()` order, and predicate consistency
//! across `is_on`, `is_off`, `is_server_wide`, `has_opted_in_world`, and
//! `opted_in_count`.
//!
//! Refs #4406.

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `DhtPolicy::from_worlds` normalizes empty iterators to `Off`,
    /// deduplicates and sorts opted-in worlds, and satisfies all state
    /// predicates consistently.
    #[test]
    fn prop_dht_policy_from_worlds_dedup_order_and_predicates(
        worlds in prop::collection::vec("[a-z0-9_-]{1,16}", 0..=16),
        probe in "[a-z0-9_-]{1,16}",
    ) {
        let expected_set: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds);

        if expected_set.is_empty() {
            prop_assert_eq!(&policy, &DhtPolicy::Off);
            prop_assert!(policy.is_off());
            prop_assert!(!policy.is_on());
            prop_assert!(!policy.is_server_wide());
            prop_assert_eq!(policy.opted_in_count(), 0);
            prop_assert!(!policy.has_opted_in_world(&probe));
            prop_assert_eq!(policy.opted_in().count(), 0);
        } else {
            prop_assert!(!policy.is_off());
            prop_assert!(policy.is_on());
            prop_assert!(!policy.is_server_wide());
            prop_assert_eq!(policy.opted_in_count(), expected_set.len());
            prop_assert_eq!(policy.has_opted_in_world(&probe), expected_set.contains(&probe));

            let iterated: Vec<String> = policy.opted_in().map(str::to_owned).collect();
            let expected_vec: Vec<String> = expected_set.iter().cloned().collect();
            prop_assert_eq!(iterated, expected_vec);
            for w in &expected_set {
                prop_assert!(policy.has_opted_in_world(w));
            }
        }
    }

    /// `DhtPolicy::from_server` toggles cleanly between `Server` and `Off`,
    /// and never reports per-world opt-ins.
    #[test]
    fn prop_dht_policy_from_server_invariants(
        enabled in any::<bool>(),
        probe in "[a-z0-9_-]{0,16}",
    ) {
        let policy = DhtPolicy::from_server(enabled);
        prop_assert_eq!(policy.is_on(), enabled);
        prop_assert_eq!(policy.is_off(), !enabled);
        prop_assert_eq!(policy.is_server_wide(), enabled);
        prop_assert_eq!(policy.opted_in_count(), 0);
        prop_assert!(!policy.has_opted_in_world(&probe));
        prop_assert_eq!(policy.opted_in().count(), 0);
    }
}

#[test]
fn default_dht_policy_is_off() {
    let policy = DhtPolicy::default();
    assert_eq!(policy, DhtPolicy::Off);
    assert!(policy.is_off());
    assert!(!policy.is_on());
}
