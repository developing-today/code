//! Property-based tests for `id_sync::dht` (Run 122 audit).
//!
//! Covers `DhtPolicy::default`, `DhtPolicy::from_server`,
//! `DhtPolicy::from_worlds` deduplication/sorting/empty-collapse, and
//! order/duplicate invariance across all query accessors.

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `DhtPolicy::default()` is `Off`, and `DhtPolicy::from_server(enabled)`
    /// satisfies every boolean predicate and reports zero per-world opt-ins.
    #[test]
    fn dht_policy_from_server_and_default_invariants(
        enabled in any::<bool>(),
        probe_world in "[a-z0-9_-]{0,24}",
    ) {
        let def = DhtPolicy::default();
        prop_assert_eq!(&def, &DhtPolicy::Off);
        prop_assert!(def.is_off());
        prop_assert!(!def.is_on());
        prop_assert!(!def.is_server_wide());
        prop_assert_eq!(def.opted_in_count(), 0);
        prop_assert!(!def.has_opted_in_world(&probe_world));
        prop_assert!(def.opted_in().next().is_none());

        let policy = DhtPolicy::from_server(enabled);
        prop_assert_eq!(policy.is_on(), enabled);
        prop_assert_eq!(policy.is_off(), !enabled);
        prop_assert_eq!(policy.is_server_wide(), enabled);
        prop_assert_eq!(policy.opted_in_count(), 0);
        prop_assert!(!policy.has_opted_in_world(&probe_world));
        prop_assert!(policy.opted_in().next().is_none());
    }

    /// `DhtPolicy::from_worlds` collapses empty input to `Off` and turns any
    /// non-empty world list into `Endpoint` with deduplicated, sorted names
    /// matching `opted_in_count`, `has_opted_in_world`, and `opted_in`.
    #[test]
    fn dht_policy_from_worlds_deduplicates_sorts_and_collapses_empty(
        worlds in prop::collection::vec("[a-z0-9_-]{1,16}", 0..=20),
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
            prop_assert!(policy.opted_in().next().is_none());
        } else {
            prop_assert!(policy.is_on());
            prop_assert!(!policy.is_off());
            prop_assert!(!policy.is_server_wide());
            prop_assert_eq!(policy.opted_in_count(), expected_set.len());
            prop_assert_eq!(
                policy.has_opted_in_world(&probe),
                expected_set.contains(&probe)
            );
            let iterated: Vec<&str> = policy.opted_in().collect();
            let expected_vec: Vec<&str> = expected_set.iter().map(String::as_str).collect();
            prop_assert_eq!(iterated, expected_vec);
        }
    }

    /// Reversing or duplicating the world list yields an identical `DhtPolicy`.
    #[test]
    fn dht_policy_from_worlds_is_order_and_duplicate_invariant(
        worlds in prop::collection::vec("[a-z0-9_-]{1,16}", 0..=16),
    ) {
        let mut reversed = worlds.clone();
        reversed.reverse();
        let mut duplicated = worlds.clone();
        duplicated.extend(worlds.iter().cloned());

        let p_orig = DhtPolicy::from_worlds(worlds);
        let p_rev = DhtPolicy::from_worlds(reversed);
        let p_dup = DhtPolicy::from_worlds(duplicated);

        prop_assert_eq!(&p_orig, &p_rev);
        prop_assert_eq!(&p_orig, &p_dup);
        prop_assert_eq!(p_orig.opted_in_count(), p_rev.opted_in_count());
        prop_assert_eq!(p_orig.opted_in_count(), p_dup.opted_in_count());
    }
}
