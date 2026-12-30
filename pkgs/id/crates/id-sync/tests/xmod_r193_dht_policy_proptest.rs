//! Property-based tests for [`id_sync::dht::DhtPolicy`] (`Refs #4406`, `Refs #29141`).
//!
//! Covers mode partitioning (`is_on`, `is_off`, `is_server_wide`), world opt-in
//! deduplication and lexicographic ordering (`from_worlds`, `opted_in`,
//! `opted_in_count`, `has_opted_in_world`), and `from_server` / `Default` invariants.

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use proptest::prelude::*;

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,20}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn from_worlds_deduplicates_sorts_and_activates_only_when_non_empty(
        worlds in prop::collection::vec(arb_world_name(), 0..24),
        probe in arb_world_name(),
    ) {
        let unique: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds);

        prop_assert_eq!(policy.is_on(), !policy.is_off());
        prop_assert!(!policy.is_server_wide());

        if unique.is_empty() {
            prop_assert_eq!(&policy, &DhtPolicy::Off);
            prop_assert!(policy.is_off());
            prop_assert!(!policy.is_on());
            prop_assert_eq!(policy.opted_in_count(), 0);
            prop_assert_eq!(policy.opted_in().count(), 0);
            prop_assert!(!policy.has_opted_in_world(&probe));
        } else {
            prop_assert!(policy.is_on());
            prop_assert!(!policy.is_off());
            prop_assert_eq!(policy.opted_in_count(), unique.len());

            let listed: Vec<&str> = policy.opted_in().collect();
            let expected: Vec<&str> = unique.iter().map(String::as_str).collect();
            prop_assert_eq!(listed, expected);

            for world in &unique {
                prop_assert!(policy.has_opted_in_world(world));
            }
            prop_assert_eq!(policy.has_opted_in_world(&probe), unique.contains(&probe));
        }
    }

    #[test]
    fn from_worlds_is_order_and_duplicate_invariant(
        mut worlds in prop::collection::vec(arb_world_name(), 0..20),
    ) {
        let forward = DhtPolicy::from_worlds(worlds.clone());
        worlds.reverse();
        let reversed = DhtPolicy::from_worlds(worlds.clone());
        let mut doubled = worlds.clone();
        doubled.extend(worlds);
        let with_dups = DhtPolicy::from_worlds(doubled);

        prop_assert_eq!(&forward, &reversed);
        prop_assert_eq!(&forward, &with_dups);
    }

    #[test]
    fn from_server_never_reports_opted_in_worlds_and_matches_mode_flags(
        enabled in any::<bool>(),
        world in arb_world_name(),
    ) {
        let policy = DhtPolicy::from_server(enabled);
        prop_assert_eq!(policy.is_on(), enabled);
        prop_assert_eq!(policy.is_off(), !enabled);
        prop_assert_eq!(policy.is_server_wide(), enabled);
        prop_assert_eq!(policy.opted_in_count(), 0);
        prop_assert_eq!(policy.opted_in().count(), 0);
        prop_assert!(!policy.has_opted_in_world(&world));

        if !enabled {
            prop_assert_eq!(policy, DhtPolicy::default());
        } else {
            prop_assert_eq!(policy, DhtPolicy::Server);
        }
    }

    #[test]
    fn mode_predicates_partition_all_policy_variants(
        mode in 0u8..3u8,
        worlds in prop::collection::vec(arb_world_name(), 1..12),
    ) {
        let policy = match mode {
            0 => DhtPolicy::Off,
            1 => DhtPolicy::Server,
            _ => DhtPolicy::from_worlds(worlds),
        };

        let is_off = policy.is_off();
        let is_server = policy.is_server_wide();
        let is_endpoint = policy.opted_in_count() > 0;

        // Exactly one of the three modes holds.
        let active_modes = usize::from(is_off) + usize::from(is_server) + usize::from(is_endpoint);
        prop_assert_eq!(active_modes, 1);
        prop_assert_eq!(policy.is_on(), is_server || is_endpoint);
        prop_assert_eq!(policy.opted_in().count(), policy.opted_in_count());
    }
}
