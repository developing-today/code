//! Property-based integration tests for `id_sync::dht::DhtPolicy` (Crate Audit 1A).
//!
//! Covers `DhtPolicy::from_server`, `DhtPolicy::from_worlds` deduplication and
//! lexicographic ordering, permutation invariance, exact partitioning of
//! `is_on`/`is_off`/`is_server_wide`, and `opted_in_count`/`has_opted_in_world`
//! consistency.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// `DhtPolicy::from_server` partitions `Off` and `Server` cleanly with
    /// zero per-world opt-ins in both cases.
    #[test]
    fn from_server_matches_mode_predicates(
        enabled in any::<bool>(),
        probe in "[a-z0-9_-]{1,20}",
    ) {
        let policy = DhtPolicy::from_server(enabled);
        prop_assert_eq!(policy.is_on(), enabled);
        prop_assert_eq!(policy.is_off(), !enabled);
        prop_assert_eq!(policy.is_server_wide(), enabled);
        prop_assert_eq!(policy.opted_in_count(), 0);
        prop_assert_eq!(policy.opted_in().count(), 0);
        prop_assert!(!policy.has_opted_in_world(&probe));
        if !enabled {
            prop_assert_eq!(policy, DhtPolicy::default());
        }
    }

    /// `DhtPolicy::from_worlds` collapses empty input to `Off`, deduplicates
    /// and sorts non-empty worlds into a canonical `BTreeSet`, and satisfies
    /// all inspection predicates consistently.
    #[test]
    fn from_worlds_deduplicates_sorts_and_satisfies_predicates(
        worlds in prop::collection::vec("[a-z0-9_-]{1,16}", 0..24),
        probe in "[a-z0-9_-]{1,16}",
    ) {
        let expected: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds.iter().cloned());

        if expected.is_empty() {
            prop_assert_eq!(&policy, &DhtPolicy::Off);
            prop_assert!(policy.is_off());
            prop_assert!(!policy.is_on());
            prop_assert!(!policy.is_server_wide());
            prop_assert_eq!(policy.opted_in_count(), 0);
            prop_assert!(!policy.has_opted_in_world(&probe));
        } else {
            prop_assert!(policy.is_on());
            prop_assert!(!policy.is_off());
            prop_assert!(!policy.is_server_wide());
            prop_assert_eq!(policy.opted_in_count(), expected.len());
            prop_assert_eq!(policy.has_opted_in_world(&probe), expected.contains(&probe));

            let listed: Vec<&str> = policy.opted_in().collect();
            let expected_vec: Vec<&str> = expected.iter().map(String::as_str).collect();
            prop_assert_eq!(listed, expected_vec);

            // Permutation invariance: reversing input produces an identical policy.
            let rev_policy = DhtPolicy::from_worlds(worlds.into_iter().rev());
            prop_assert_eq!(rev_policy, policy);
        }
    }
}
