//! Property-based tests for `dht::DhtPolicy` invariants, ordering, and mode partitioning.
//!
//! Run 167 audit batch (`id-sync-audit-035249-dht-v1`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use proptest::prelude::*;

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,19}"
}

proptest! {
    #[test]
    fn prop_from_server_mode_partition_and_empty_worlds(
        enabled in any::<bool>(),
        probe in world_name_strategy(),
    ) {
        let policy = DhtPolicy::from_server(enabled);
        prop_assert_eq!(policy.is_on(), enabled);
        prop_assert_eq!(policy.is_off(), !enabled);
        prop_assert_eq!(policy.is_server_wide(), enabled);
        prop_assert_eq!(policy.opted_in_count(), 0);
        prop_assert!(policy.opted_in().next().is_none());
        prop_assert!(!policy.has_opted_in_world(&probe));
        if enabled {
            prop_assert_eq!(policy, DhtPolicy::Server);
        } else {
            prop_assert_eq!(policy, DhtPolicy::Off);
        }
    }

    #[test]
    fn prop_from_worlds_dedup_sorted_and_nonempty_is_on(
        worlds in prop::collection::vec(world_name_strategy(), 0..24),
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
        } else {
            prop_assert!(policy.is_on());
            prop_assert!(!policy.is_off());
            prop_assert!(!policy.is_server_wide());
            prop_assert_eq!(policy.opted_in_count(), expected.len());
            let listed: Vec<&str> = policy.opted_in().collect();
            let expected_vec: Vec<&str> = expected.iter().map(String::as_str).collect();
            prop_assert_eq!(listed, expected_vec);
            prop_assert_eq!(policy, DhtPolicy::Endpoint(expected));
        }
    }

    #[test]
    fn prop_has_opted_in_world_exact_membership_and_permutation_invariance(
        worlds in prop::collection::vec(world_name_strategy(), 1..16),
        probe in world_name_strategy(),
    ) {
        let mut reversed = worlds.clone();
        reversed.reverse();
        let mut duplicated = worlds.clone();
        duplicated.extend(worlds.iter().cloned());

        let p_orig = DhtPolicy::from_worlds(worlds.clone());
        let p_rev = DhtPolicy::from_worlds(reversed);
        let p_dup = DhtPolicy::from_worlds(duplicated);

        prop_assert_eq!(&p_orig, &p_rev);
        prop_assert_eq!(&p_orig, &p_dup);

        let set: BTreeSet<String> = worlds.into_iter().collect();
        for w in &set {
            prop_assert!(p_orig.has_opted_in_world(w));
        }
        prop_assert_eq!(p_orig.has_opted_in_world(&probe), set.contains(&probe));
    }

    #[test]
    fn prop_endpoint_manual_empty_variant_still_reports_on_with_zero_count(
        probe in world_name_strategy(),
    ) {
        let manual = DhtPolicy::Endpoint(BTreeSet::new());
        prop_assert!(manual.is_on());
        prop_assert!(!manual.is_off());
        prop_assert!(!manual.is_server_wide());
        prop_assert_eq!(manual.opted_in_count(), 0);
        prop_assert!(manual.opted_in().next().is_none());
        prop_assert!(!manual.has_opted_in_world(&probe));
        prop_assert_ne!(manual, DhtPolicy::from_worlds(Vec::<String>::new()));
    }

    #[test]
    fn prop_default_equals_off_and_clone_debug_stability(
        worlds in prop::collection::vec(world_name_strategy(), 0..8),
    ) {
        let def = DhtPolicy::default();
        prop_assert_eq!(def.clone(), DhtPolicy::Off);
        prop_assert!(!format!("{def:?}").is_empty(), "expected the asserted condition to hold");

        let srv = DhtPolicy::from_server(true);
        prop_assert_eq!(srv.clone(), DhtPolicy::Server);
        prop_assert!(!format!("{srv:?}").is_empty(), "expected the asserted condition to hold");

        let ep = DhtPolicy::from_worlds(worlds);
        prop_assert_eq!(ep.clone(), ep.clone());
        prop_assert!(!format!("{ep:?}").is_empty(), "expected the asserted condition to hold");
    }
}
